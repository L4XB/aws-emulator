Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 25208730feb4a9edc212952d5e0098fe67f1a24d

# ecs__logs__secretsmanager: neither task of the secrets valueFrom json-key injection differential settles, so the scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `25208730feb4a9edc212952d5e0098fe67f1a24d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: two Fargate tasks whose container `secrets` entries reference a Secrets Manager secret — one bare ARN, one with a `:<json-key>::` selector — never reach a terminal state, so neither the positive injection differential nor the missing-key refusal is ever observable.

AWS:      recorded behavior only for the data-plane half (ECS documents the `arn:...:secret:<name>:<json-key>:<version-stage>:<version-id>` valueFrom form). The recording registers two FARGATE/awsvpc 256/512 revisions over the same secret, runs one task each, and both settle: the positive task reaches lastStatus STOPPED with its container's exitCode reporting that the bare reference injected the whole JSON document while the selector reference injected exactly the value of the named key (and its awslogs stream carries the marker line whose `just_key_len` equals the key's value length and whose `whole_len` is strictly greater); the negative task, whose selector names a key the secret does not contain, stops with stopCode 'TaskFailedToStart', its container never runs (no exitCode) and the stoppedReason names the secret or the missing key. The round-trip half already passes: DescribeTaskDefinition returns both valueFrom strings byte-for-byte.
Emulator: the check is killed at its 60 s budget ('the check timed out: its process outlived its 60s budget and was killed'). Neither task settles — the positive task never reaches STOPPED with a container exitCode, no log stream carries the marker line, and the negative task never stops with TaskFailedToStart — so no part of the selector behavior is served.
Why:      a client cannot tell whether a json-key selector injects one value or the entire secret document, and a revision naming a key that does not exist is never refused at task start; a credential meant to be a single field can silently become the whole JSON document, and the misconfiguration surfaces only against real AWS.
Fix:      the ECS task-start secret-resolution path — resolving `secrets[].valueFrom` (including the json-key suffix) into the container environment, driving the task to STOPPED with per-container exitCodes and awslogs output, and failing the task with stopCode 'TaskFailedToStart' and a reason naming the secret/key when the selector cannot be resolved.
Traces:   failing check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key. The suite marked this check neither ALREADY FILED nor OWNED, so it carries no current replay key. Several open issues describe this same scenario and should be merged with this filing by a triager: 20261218T071440Z-ecs-logs-secretsmanager-ecs-tasks-with-a-secrets.md, 20261218T040451Z-ecs-logs-secretsmanager-tasks-with-a-secrets-manager.md, 20261217T155151Z-ecs-logs-secretsmanager-the-ecs-secrets-valuefrom-json-205063.md, 20261217T140955Z-ecs-logs-secretsmanager-the-ecs-secrets-valuefrom-json.md, 20261217T063817Z-ecs-logs-secretsmanager-the-secrets-manager-json-key.md, 20261217T032104Z-ecs-logs-secretsmanager-an-ecs-secret-with-a.md and 20261216T161935Z-ecs-logs-secretsmanager-a-secrets-valuefrom-json-key.md.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 876/1109 passed (79.0%), 171 mismatched, 62 errored, bootstrap_signal false. Service heading `### ecs__logs__secretsmanager`: 1/3 (33%), 1 failed (1 unloadable) — the check below, carrying no ALREADY FILED / OWNED marker.

[mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
  Error: the check timed out: its process outlived its 60s budget and was killed
  Expected (AWS): the positive task reaches lastStatus STOPPED with container `app` exitCode == the OK code (every other code encodes a specific failure: selector ignored / JUST_KEY empty / WHOLE not the whole document / wrong key selected); its awslogs stream contains a marker line whose just_key_len equals len(PASSWORD value) and whose whole_len is strictly greater; the negative task reports stopCode 'TaskFailedToStart', container `app` with no exitCode, and a stoppedReason naming the secret or the missing key.
  Actual (emulator): nothing graded — the `_await_stopped` polls for both tasks never see lastStatus STOPPED, so the injection differential, the log marker and the missing-key refusal are all unobserved. The task-definition round-trip assertion (both valueFrom strings returned byte-for-byte, the bare ARN and `<arn>:PASSWORD::`) passes before the hang.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateSecret with a JSON SecretString containing a PASSWORD key; create a VPC/subnet/security group with egress, a CloudWatch log group and an ECS cluster and execution role.
3. RegisterTaskDefinition (positive): FARGATE, awsvpc, cpu 256 / memory 512, awslogs driver, container `app` with secrets [{name: WHOLE, valueFrom: <secret ARN>}, {name: JUST_KEY, valueFrom: <secret ARN>:PASSWORD::}] and a command that compares JUST_KEY against the PASSWORD value inside WHOLE and prints only the two lengths.
4. RegisterTaskDefinition (negative): the same, but the selector names a key absent from the secret.
5. RunTask each (launchType FARGATE, assignPublicIp ENABLED) and poll DescribeTasks for lastStatus STOPPED.
6. Observed: neither task ever reaches STOPPED; the check is killed at its 60 s budget before any exit code, log marker or TaskFailedToStart reason is produced.
