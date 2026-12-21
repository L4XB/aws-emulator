Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: dba5b70597de77e326b5ce82b40ed79386210da6

# ecs__logs__secretsmanager: Fargate tasks whose container secrets use a Secrets Manager json-key valueFrom still never settle, so the selector-injection differential reaches no verdict

> _Note: this issue was identified against the code base at commit `dba5b70597de77e326b5ce82b40ed79386210da6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: a task whose container definition carries a `secrets` entry with a Secrets Manager json-key valueFrom never reaches a terminal state, neither for the positive (existing key) nor the negative (absent key) task, so none of the injection observables is ever produced.

AWS: a container `secrets` entry may name a json key with the suffix form <secret-arn>:<json-key>:<version-stage>:<version-id> (the last two left empty). AWS injects ONLY that key's value for the suffixed reference, and the whole SecretString document for the bare ARN reference; the two references round-trip byte-for-byte through DescribeTaskDefinition. The positive task therefore runs its container to completion (containers[].exitCode 0 for a probe that compares the two values, plus its marker line in the configured awslogs stream under the declared streamPrefix). A `secrets` entry naming a json key the secret does not contain makes the task fail BEFORE the container runs: DescribeTasks reports stopCode 'TaskFailedToStart', the container has no exitCode, and stoppedReason names the secret or the missing key (AWS documents this in 'Specifying sensitive data using Secrets Manager'; Smithy: ecs Secret.valueFrom, ContainerDefinition.secrets, Task.stopCode/stoppedReason and Container.exitCode are the modelled read-backs).

Emulator: the check is killed — 'the check timed out: its process outlived its 60s budget and was killed' — with no assertion reached. Neither RunTask-ed task settles: the positive task never produces an exitCode or a log stream carrying its marker line, and the negative task never reaches stopCode 'TaskFailedToStart' with a stoppedReason naming the key. Hypothesis: the task data plane never executes the container and never classifies a secret-resolution failure as a start failure, so every wait in the scenario is unsatisfiable.

Why: a client cannot verify — and in this emulator cannot get — the central guarantee of Secrets Manager injection: that a json-key selector narrows the injected value and that a bad selector fails the task loudly instead of injecting an empty string. Both the happy path (an application that reads exactly one key out of a credentials document) and the guard rail (a typo in the key stopping the deployment) are silently unavailable, and because tasks hang rather than fail, a deployment pipeline waits forever instead of rolling back.

Fix: the ECS task data plane — run the container so `secrets` are resolved and injected (json-key suffix selecting one key, bare ARN injecting the whole document) and its stdout reaches the awslogs destination — plus the secret-resolution failure path that must stop the task before the container runs with stopCode 'TaskFailedToStart' and a stoppedReason naming the secret/key.

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

Many OPEN issues describe this same scenario but none carries this check's replay key, so none covers it (the suite marked the check neither ALREADY FILED nor OWNED): 20261216T161935Z-ecs-logs-secretsmanager-a-secrets-valuefrom-json-key.md, 20261217T063817Z, 20261217T140955Z, 20261217T155151Z, 20261218T040451Z, 20261218T181405Z, 20261219T084254Z, 20261219T120003Z, 20261220T084925Z, 20261220T101317Z, 20261220T202924Z, 20261220T213442Z and 20261220T222511Z (all '…ecs-logs-secretsmanager…' files).

## Evidence
Suite report, '### ecs__logs__secretsmanager' 1/3 (33%), 1 failed, check NOT marked ALREADY FILED or OWNED:

[mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
  Error: the check timed out: its process outlived its 60s budget and was killed

Expected (AWS):
- DescribeTaskDefinition returns secrets {'WHOLE': '<secret-arn>', 'JUST_KEY': '<secret-arn>:PASSWORD::'} byte-for-byte.
- the positive task stops with containers[0].exitCode 0 and its awslogs stream (prefix '<streamPrefix>/container/<container>/…') holds a marker line whose just_key_len equals the length of the PASSWORD value and whose whole_len is strictly greater.
- the negative task (json key absent from the secret) stops with stopCode 'TaskFailedToStart', NO exitCode on the container, and a stoppedReason naming the missing key or the secret.
Actual (emulator): the process is killed at its budget before any of these reads returns the expected state — neither task settles. The 60 s figure is the harness budget and the key/value lengths are per-run values; the requirements are the selector semantics and the TaskFailedToStart classification.

## Steps to Reproduce
1. git_clone this checkout and boot the emulator.
2. secretsmanager CreateSecret with SecretString = compact JSON {"USERNAME":"…","PASSWORD":"<pw>"}; logs CreateLogGroup; create a task execution role allowed to read that secret and write those logs.
3. ecs RegisterTaskDefinition twice (Fargate, awsvpc, awslogs with a streamPrefix): both with secrets [{name:'WHOLE', valueFrom:'<arn>'}, {name:'JUST_KEY', valueFrom:'<arn>:PASSWORD::'}] for the positive, and ':NO_SUCH_KEY_IN_THIS_SECRET::' for the negative.
4. DescribeTaskDefinition and check both valueFrom strings round-trip unchanged.
5. ecs RunTask for each in a cluster with a public awsvpcConfiguration; poll DescribeTasks until each stops.
6. Read the positive task's exitCode and its log stream's marker line; read the negative task's stopCode, stoppedReason and container exitCode.
7. Re-replay check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.
