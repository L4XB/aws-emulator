Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 29362664935adf2aa519680a64fad689be3968a2

# ecs__logs__secretsmanager: Fargate tasks whose container secrets use a Secrets Manager json-key valueFrom never settle, so the json-key selector injection differential and the missing-key refusal reach no verdict

> _Note: this issue was identified against the code base at commit `29362664935adf2aa519680a64fad689be3968a2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: two Fargate tasks whose container `secrets` reference the same Secrets Manager secret — one by bare ARN, one with a `:<json-key>::` selector — never reach a terminal state, so neither the positive injection differential nor the missing-key start failure is ever observable. The check is killed at its 60 s budget with nothing graded.

AWS:      Smithy (com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113) models Secret with required members `name` and `valueFrom`, documented as "The secret to expose to the container. The supported values are either the full ARN of the Secrets Manager secret or the full ARN of the parameter in the SSM Parameter Store", and ECS documents the extended Secrets Manager form `arn:aws:secretsmanager:<region>:<account>:secret:<name>-<suffix>:<json-key>:<version-stage>:<version-id>`. The rest is recorded behavior only. The recording registers two FARGATE/awsvpc 256/512 revisions over one secret whose SecretString is a compact two-key JSON document, runs one task each, and both settle: the positive task reaches DescribeTasks lastStatus 'STOPPED' with container `app` exitCode 0 — the probe's other exit codes each encode a specific divergence (selector ignored, selector value empty, bare reference not the whole document, wrong key selected) — and its awslogs stream `<prefix>/app/<task-id>` carries a marker line whose `just_key_len` equals the length of the selected key's value and whose `whole_len` is strictly greater; the negative task, whose selector names a key the secret does not contain, stops with stopCode 'TaskFailedToStart', its container `app` has no exitCode at all, and stoppedReason names the secret or the missing json-key (fixed text is AWS's start-failure sentence, the variable parts are the secret ARN and the json-key copied from the request's valueFrom).
Emulator: nothing is served past the control-plane round trip. The replay reports "Error: the check timed out: its process outlived its 60s budget and was killed". DescribeTaskDefinition does return both valueFrom strings byte-for-byte (the bare ARN and `<arn>:PASSWORD::`), and that assertion passes; from there neither task ever reaches lastStatus 'STOPPED', no container exitCode is ever produced, no awslogs stream receives the marker line, and the negative task never acquires stopCode 'TaskFailedToStart' or a stoppedReason. No HTTP error status and no error code are returned — DescribeTasks keeps answering a non-terminal lastStatus until the process is killed.
Why:      a client cannot tell whether a json-key selector injects one field or the entire secret document. A credential intended to be a single JSON field can silently become the whole document (or be empty) with no observable difference, and a revision naming a json-key the secret does not contain is never refused at task start — the misconfiguration surfaces only against real AWS, after deployment. Operators also lose the stoppedReason that names the secret/key, which is the only actionable signal for this failure class.
Fix:      the ECS task-start secret-resolution path — resolving `secrets[].valueFrom` including the json-key suffix into the container environment, driving the task through to lastStatus 'STOPPED' with per-container exitCodes and awslogs delivery, and failing task start with stopCode 'TaskFailedToStart' plus a stoppedReason naming the secret and the unresolvable json-key when the selector cannot be resolved.
Traces:   failing check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key. The suite marked this check neither ALREADY FILED nor OWNED, so it carries no current replay key. Several open issues describe this same scenario and should be merged with this filing by a triager: 20261218T111255Z-ecs-logs-secretsmanager-neither-task-of-the-secrets.md, 20261218T110401Z-ecs-logs-secretsmanager-a-fargate-task-whose-container.md, 20261218T071440Z-ecs-logs-secretsmanager-ecs-tasks-with-a-secrets.md, 20261218T040451Z-ecs-logs-secretsmanager-tasks-with-a-secrets-manager.md, 20261217T155151Z-ecs-logs-secretsmanager-the-ecs-secrets-valuefrom-json-205063.md, 20261217T140955Z-ecs-logs-secretsmanager-the-ecs-secrets-valuefrom-json.md, 20261217T063817Z-ecs-logs-secretsmanager-the-secrets-manager-json-key.md, 20261217T032104Z-ecs-logs-secretsmanager-an-ecs-secret-with-a.md and 20261216T161935Z-ecs-logs-secretsmanager-a-secrets-valuefrom-json-key.md.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 876/1109 passed (79.0%), 171 mismatched, 62 errored, 0 skipped, bootstrap_signal false. Service heading `### ecs__logs__secretsmanager`: 1/3 (33%), 1 failed (1 unloadable) — the check below, carrying no ALREADY FILED / OWNED marker.

[mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
  Error: the check timed out: its process outlived its 60s budget and was killed

  Passes before the hang: DescribeTaskDefinition on the positive revision returns secrets exactly {'WHOLE': '<secret ARN>', 'JUST_KEY': '<secret ARN>:PASSWORD::'} — both references round-trip byte-for-byte and stay distinct.

  Expected (AWS):
    - DescribeTasks(positive task) -> lastStatus 'STOPPED', container 'app' exitCode 0 (exit 3 = selector ignored / whole document injected into JUST_KEY; 4 = JUST_KEY empty or unset; 5 = WHOLE was not the whole JSON document; 8 = JUST_KEY was not the value of the "PASSWORD" key inside WHOLE)
    - GetLogEvents(logGroupName=<group>, logStreamName='sim2real/app/<task-id>') -> a line 'sim2real-marker just_key_len=<len(PASSWORD value)> whole_len=<len(document)>' with whole_len > just_key_len
    - DescribeTasks(negative task) -> stopCode 'TaskFailedToStart', container 'app' with exitCode absent, stoppedReason containing the missing json-key name or the word 'secret'

  Actual (emulator): nothing graded. The `_await_stopped` polls (600 s cap, 10 s interval) for both tasks never observe lastStatus 'STOPPED', so no exitCode, no log marker and no TaskFailedToStart stopCode/stoppedReason is ever produced; the runner kills the process at its 60 s budget before the check's own AssertionError ("timed out after 600.0s waiting for the <label> task reaches STOPPED") can be emitted.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. secretsmanager CreateSecret with SecretString = a compact JSON document with two keys, e.g. {"USERNAME":"sim2real-user","PASSWORD":"<value>"} (separators ',' and ':' so '"PASSWORD":"<value>"' is a literal substring). Confirm GetSecretValue returns it byte-for-byte.
3. logs CreateLogGroup for the task's awslogs destination; create an ECS execution role trusting ecs-tasks.amazonaws.com with secretsmanager:GetSecretValue on that secret ARN and logs:CreateLogStream/PutLogEvents.
4. Create an ECS cluster and a VPC/public subnet/default security group with internet egress.
5. RegisterTaskDefinition (positive): networkMode 'awsvpc', requiresCompatibilities ['FARGATE'], cpu '256', memory '512', executionRoleArn as above, container 'app' (image public.ecr.aws/docker/library/busybox:1.36) with secrets [{name:'WHOLE', valueFrom:'<secret ARN>'}, {name:'JUST_KEY', valueFrom:'<secret ARN>:PASSWORD::'}], logConfiguration awslogs with awslogs-stream-prefix 'sim2real', and a command that exits non-zero if JUST_KEY is empty, if WHOLE is not a JSON object, if JUST_KEY equals WHOLE, or if WHOLE does not contain '"PASSWORD":"$JUST_KEY"', and otherwise prints 'sim2real-marker just_key_len=${#JUST_KEY} whole_len=${#WHOLE}' and exits 0.
6. RegisterTaskDefinition (negative): identical, but JUST_KEY's valueFrom names a json-key the secret does not contain, e.g. '<secret ARN>:NO_SUCH_KEY_IN_THIS_SECRET::'.
7. RunTask each with launchType 'FARGATE', count 1, awsvpcConfiguration assignPublicIp 'ENABLED'.
8. Poll DescribeTasks for lastStatus 'STOPPED'. Observed: neither task ever reaches STOPPED; no container exitCode, no 'sim2real-marker' log line in the awslogs stream, and no stopCode 'TaskFailedToStart' / stoppedReason naming the missing key is ever served, and the check is killed at its 60 s budget.
