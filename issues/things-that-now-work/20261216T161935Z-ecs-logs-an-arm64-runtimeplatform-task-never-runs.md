Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs.ecs-runtime-platform-arm64-task-reports-aarch64-to-its-own-process ecs__logs.log-workload-producers-awslogs-long-line-split-at-event-size-limit
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: f13c9ffd9ac688682750734e00fb598299bd77e1

# ecs__logs: an ARM64 runtimePlatform task never runs, so cpuArchitecture is recorded but never honoured (no aarch64 uname from the container)

> _Note: this issue was identified against the code base at commit `f13c9ffd9ac688682750734e00fb598299bd77e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1 — two revisions of one family differing only in runtimePlatform.cpuArchitecture (ARM64 and X86_64) are registered and read back correctly, but running them produces no terminal task state and no container stdout, so the architecture the scheduler actually honours is never observable and the check is killed at its budget. Failing check: ecs__logs.ecs-runtime-platform-arm64-task-reports-aarch64-to-its-own-process.

AWS: Smithy (services/service-com-amazonaws-ecs-amazonec2containerservicev20141113) Task$lastStatus/Task$desiredStatus ("see Task Lifecycle") and Container$exitCode ("The exit code returned from the container"); the semantics of runtimePlatform are that the task is placed on the requested cpuArchitecture, not merely that the field round-trips. On AWS the recording completes: both tasks reach lastStatus STOPPED with container exitCode 0, and the awslogs stream of each (stream name "ecs/app/<task-id>") contains the output of `uname -m` — "aarch64" for the ARM64 revision and "x86_64" for the X86_64 revision.

Emulator: RegisterTaskDefinition does return runtimePlatform.cpuArchitecture ARM64 and X86_64 as requested, but the check is killed at its 60 s harness budget before the two RunTask results settle — neither task is observed STOPPED with exitCode 0 and neither awslogs stream yields a `uname -m` line. No refusal is involved: the field is stored and never acted on, and the containers never execute.

Why: a client choosing Graviton for cost or compatibility has no way to confirm the architecture it asked for was used; an image with no arm64 manifest would surface on AWS as CannotPullContainerError, which here is indistinguishable from "nothing ran". Architecture-sensitive workloads cannot be validated at all.

Fix: the ECS task runtime (the component that executes containerDefinitions[].command and must honour runtimePlatform.cpuArchitecture when placing/launching the task) together with the task-state writer that must report STOPPED with the container's exitCode, and the awslogs driver that must deliver the container's stdout to ecs/app/<task-id>.

Related already-open issues on this heading, which the replay report does not record as carrying this check's replay key: 20261104T062603Z-ecs-logs-the-awslogs-driver-never-delivers-awsvpc.md and 20261111T030649Z-ecs-logs-6-net-new-causes-execution-role.md.

Traces: ecs__logs.ecs-runtime-platform-arm64-task-reports-aarch64-to-its-own-process.

## Evidence
[mismatch] ecs__logs.ecs-runtime-platform-arm64-task-reports-aarch64-to-its-own-process
Error: the check timed out: its process outlived its 60s budget and was killed

The check registers two revisions of one family with command ["sh","-c","uname -m"] and awslogs, asserts the registered runtimePlatform values (these pass), then RunTasks both, awaits {"STOPPED"} with timeout_s=900 each, asserts both container exitCodes are 0, and finally requires "aarch64" in the ARM64 task's log messages and "x86_64" in the X86_64 task's.

Expected (AWS): both tasks stop with exitCode 0 and their awslogs streams carry aarch64 and x86_64 respectively.
Actual (emulator): the process is killed at its budget with the post-RunTask assertions unevaluated — no terminal task state and no container output are observed.

Task ARNs, stream names and generated families in the recording are per-run values, not requirements.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. RegisterTaskDefinition twice in one family with identical containers (command ["sh","-c","uname -m"], awslogs to a log group) differing only in runtimePlatform.cpuArchitecture: ARM64 and X86_64.
3. RunTask both revisions and poll DescribeTasks until lastStatus STOPPED.
   -> AWS: both report container exitCode 0.
   -> Emulator: the tasks never settle within the budget.
4. Read the awslogs stream ecs/app/<task-id> for each.
   -> AWS: the ARM64 task's stream contains "aarch64" and the X86_64 task's contains "x86_64".
   -> Emulator: no `uname -m` output is delivered.
5. Re-replay ecs__logs.ecs-runtime-platform-arm64-task-reports-aarch64-to-its-own-process.
