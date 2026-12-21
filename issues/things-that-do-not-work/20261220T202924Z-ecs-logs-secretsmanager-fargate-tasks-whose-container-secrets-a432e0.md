Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 2c1b67277901e69f5b775918faed9bbd6d02493e

# ecs__logs__secretsmanager: Fargate tasks whose container secrets use a Secrets Manager json-key valueFrom never settle, so the json-key selector injection differential still reaches no verdict

> _Note: this issue was identified against the code base at commit `2c1b67277901e69f5b775918faed9bbd6d02493e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: two Fargate tasks whose container `secrets` reference the SAME Secrets Manager secret twice — once as the bare ARN and once with the json-key suffix form — never reach a terminal state, so neither half of the json-key selector contract is ever observable: not the positive injection differential (the selector variable must hold ONLY that key's value while the bare reference holds the whole JSON document) and not the negative start refusal (a json-key the secret does not contain must stop the task before its container runs). The scenario is killed at the runner's 60 s wall clock with no assertion reached. Failing check: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

  AWS: the reference SHAPE is modelled — Smithy: ecs#Secret{name (required, String), valueFrom (required, String)}, whose documentation states valueFrom is "either the full ARN of the Secrets Manager secret or the full ARN of the parameter in the SSM Parameter Store"; ecs#Task carries lastStatus, stopCode (enum TaskStopCode), stoppedReason and per-container exitCode, which are the members this contract is read through. The END-TO-END injection itself is recorded behavior only, documented at https://docs.aws.amazon.com/AmazonECS/latest/developerguide/secrets-envvar-secrets-manager.html, which defines the suffix form `<secret-arn>:<json-key>:<version-stage>:<version-id>` with the trailing two segments left empty. Recorded AWS behavior: (a) DescribeTaskDefinition round-trips both references byte-for-byte and keeps them distinct — the bare ARN and `<arn>:<json-key>::`; (b) the task whose json-key the secret contains starts and the container sees only that key's value in the selected variable while the bare reference receives the whole JSON document, so the task reaches lastStatus STOPPED with container exitCode 0 and its awslogs stream carries the probe's marker line, in which the selected value's length equals the length of that key's value in the secret and is strictly less than the whole document's length; (c) the task naming a json-key absent from the secret is stopped before its container ever runs — stopCode is the fixed token `TaskFailedToStart`, the container has NO exitCode, and stoppedReason names the secret or the missing json-key (fixed text is AWS's start-failure sentence for an unresolvable secret; the variable parts are the secret ARN and the json-key taken from the request's valueFrom).

  Emulator: nothing in that sequence completes. The replay reports `the check timed out: its process outlived its 60s budget and was killed`. Every internal wait in this scenario raises its own AssertionError quoting its last read when exceeded (180 s while the execution role propagates to RunTask, 600 s per task to reach STOPPED, 300 s for the marker line to reach CloudWatch Logs), so a kill rather than a quoted timeout shows the emulator was still blocked on the task lifecycle: neither task settled, no container exitCode was ever produced, no awslogs event was ever delivered, and no stopCode/stoppedReason was ever set.

  Why: a client using the standard json-key selector to inject one field of a JSON secret can observe nothing at all. It cannot confirm the selector was applied rather than the whole document injected, and it never receives the TaskFailedToStart refusal that tells it a referenced json-key is absent from the secret, so a misconfigured secret reference fails silently and indefinitely instead of stopping the task with an actionable reason.

  Fix: the ECS task lifecycle / container-runtime state that resolves container `secrets` — the RunTask and task-state-transition path that must fetch the Secrets Manager value, apply the valueFrom json-key suffix to the selected variable only, leave the bare reference as the whole document, drive the task through RUNNING to STOPPED and emit the container's stdout to the configured awslogs group — plus the start-time refusal in that same path that must set stopCode `TaskFailedToStart` with a stoppedReason naming the secret and the missing json-key, and leave the container with no exitCode, when the json-key is not present in the secret.

  Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

The replay report did NOT mark this check as owned by any open issue in this run, so it is filed here. Open issues describing the same scenario, named so a fixer can join them rather than treat this as new: 20261217T063817Z-ecs-logs-secretsmanager-the-secrets-manager-json-key.md, 20261218T181405Z-ecs-logs-secretsmanager-tasks-whose-container-secrets-use.md, 20261219T084254Z-ecs-logs-secretsmanager-the-secrets-manager-json-key-4d3bf0.md, 20261219T120003Z-ecs-logs-secretsmanager-tasks-whose-container-secrets-use-d658df.md, 20261220T084925Z-ecs-logs-secretsmanager-the-secrets-manager-json-key-c5ffa4.md, 20261220T101317Z-ecs-logs-secretsmanager-the-secrets-manager-json-key-b1258b.md. This is not a refusal regression: the check is killed on a wait, not refused by an error code.

## Evidence
Check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key (verdict: mismatch).
Expected (AWS): DescribeTaskDefinition returns container secrets {WHOLE: <secret-arn>, JUST_KEY: <secret-arn>:<json-key>::} byte-for-byte and distinct; the positive Fargate task reaches lastStatus STOPPED with container exitCode 0 (the in-container probe exits 3 if the selector was ignored, 4 if nothing was injected for the selector, 5 if the bare reference was not the whole JSON document, 8 if the wrong key was selected); the awslogs stream <stream-prefix>/app/<task-id> carries the marker line whose just_key_len equals the length of the selected key's value and whose whole_len is strictly greater; the negative task (json-key absent from the secret) reaches STOPPED with stopCode `TaskFailedToStart`, no container exitCode, and a stoppedReason naming the secret or the missing json-key.
Actual (emulator): `the check timed out: its process outlived its 60s budget and was killed`. Because every poll in the scenario raises its own AssertionError quoting its last observed value on timeout (180 s / 600 s / 300 s budgets, all far above the 60 s wall clock reached), the kill shows the emulator was still blocked on the task lifecycle — no exitCode, no marker line, no stopCode and no stoppedReason was ever observable.

## Steps to Reproduce
1. secretsmanager CreateSecret with a compact two-key JSON SecretString ({"USERNAME":"...","PASSWORD":"<value>"}); GetSecretValue to confirm it is stored byte-for-byte.
2. logs CreateLogGroup; iam CreateRole trusting ecs-tasks.amazonaws.com, attach AmazonECSTaskExecutionRolePolicy plus an inline policy granting secretsmanager:GetSecretValue on that secret and logs:CreateLogStream / logs:PutLogEvents on the group.
3. ecs RegisterTaskDefinition twice (networkMode awsvpc, requiresCompatibilities FARGATE, cpu 256, memory 512, awslogs logConfiguration pointing at that log group) with container secrets [{name: WHOLE, valueFrom: <arn>}, {name: JUST_KEY, valueFrom: <arn>:PASSWORD::}]; for the negative revision use a json-key the secret does not contain.
4. ecs DescribeTaskDefinition and confirm both secret references round-trip distinctly.
5. ecs CreateCluster, then RunTask (launchType FARGATE, awsvpcConfiguration on a public subnet, assignPublicIp ENABLED) for each revision.
6. Poll DescribeTasks until lastStatus is STOPPED for both tasks; read the container exitCode and the awslogs marker line for the positive task, and stopCode/stoppedReason for the negative one.
7. Observe that neither task ever settles and the check is killed at the runner's 60 s budget with no assertion reached.
8. Replay: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.
