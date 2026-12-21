Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 58c8b3cb7440d1d34a37befe776a1eb88c60812a

# ecs__logs__secretsmanager: neither task of the Secrets Manager json-key valueFrom differential ever settles, so the selector-injection scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `58c8b3cb7440d1d34a37befe776a1eb88c60812a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RunTask

## Description
Cause 1 of 1: ECS Fargate tasks whose container `secrets` entries use a Secrets Manager valueFrom with a json-key suffix never reach a settled (STOPPED) state, so the whole json-key injection differential is killed at the client's session budget before any of its assertions run. Failing check: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

AWS: recorded behavior only for the settlement itself — the ECS Smithy model defines RunTask/DescribeTasks and the Secret structure's `valueFrom`, but the json-key selector semantics live in the ECS documentation (secrets-envvar-secrets-manager), not in the model. What the recording shows is: (a) a `secrets` entry whose valueFrom is `<secret-arn>:<json-key>::` injects ONLY that key's value, while a bare `<secret-arn>` injects the whole JSON document, and both references round-trip byte-for-byte through DescribeTaskDefinition; (b) the positive task runs to completion and DescribeTasks reports the container with exitCode 0, and its stdout marker line reaches the configured awslogs log group; (c) a `secrets` entry naming a json-key the secret does not contain stops the task BEFORE the container runs — DescribeTasks reports stopCode "TaskFailedToStart", the container carries no exitCode, and stoppedReason names the secret/missing key so an operator can act on it.

Emulator: none of that is observable. The suite reports the check killed at its 60s budget — 'the check timed out: its process outlived its 60s budget and was killed' — with no assertion evaluated. Both tasks are launched and then polled for a STOPPED state (the check's own bound is 600s for task settlement and 300s for log delivery), and neither the positive task nor the negative one settles inside a client session. So the emulator yields no exitCode, no stopCode/stoppedReason for the missing-key refusal, and no log events for the marker line.

Why: a client that runs a task and waits for it — the ECS task-stopped waiter, `aws ecs run-task` followed by `wait tasks-stopped`, any CI job or Step Functions `ecs:runTask.sync` integration — never returns against the emulator. Beyond the hang, every behavior that only a settled task exposes is lost: a caller cannot tell whether the json-key selector was honoured, whether the bare reference injected the whole document, or that a json-key absent from the secret fails the task at start instead of silently injecting an empty value (which would let a container boot with an empty credential).

Fix: the ECS task lifecycle/state machine that advances a RunTask-created task through its container-start and terminal states, and the secret-resolution step that runs before the container starts (the valueFrom json-key parsing and the TaskFailedToStart refusal it must raise), plus the awslogs delivery that carries container stdout to the configured log group.

Related open issues describing the same scenario but not reported as owning this check's replay key: 20261218T111255Z-ecs-logs-secretsmanager-neither-task-of-the-secrets.md, 20261218T110401Z-ecs-logs-secretsmanager-a-fargate-task-whose-container.md, 20261218T071440Z-ecs-logs-secretsmanager-ecs-tasks-with-a-secrets.md, 20261217T032104Z-ecs-logs-secretsmanager-an-ecs-secret-with-a.md. None was reported as covering this check, so it is filed here.

Traces: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key.

## Evidence
Expected (recorded AWS behavior): DescribeTaskDefinition returns secrets {WHOLE: <secret-arn>, JUST_KEY: <secret-arn>:PASSWORD::}; the positive task settles STOPPED with container 'app' exitCode 0 and its awslogs stream carries the marker line with just_key_len == len(PASSWORD value) and whole_len > just_key_len; the negative task (json-key absent from the secret) settles with stopCode "TaskFailedToStart", no container exitCode, and a stoppedReason naming the missing key or the secret.

Actual (emulator): no assertion reached. The suite reports for ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key:
  [mismatch] Error: the check timed out: its process outlived its 60s budget and was killed
The check's internal bounds are _TASK_TIMEOUT_S = 600.0 for a task to reach STOPPED and _LOG_TIMEOUT_S = 300.0 for the marker line, so the client session is spent polling DescribeTasks for a terminal task that never arrives. No exitCode, no stopCode/stoppedReason and no log events are ever produced.

## Steps to Reproduce
1. CreateSecret with a JSON SecretString containing keys PASSWORD and USERNAME.
2. CreateLogGroup for awslogs delivery and create an ECS execution role granting secretsmanager:GetSecretValue on the secret plus logs write on the group.
3. RegisterTaskDefinition (Fargate, awsvpc, awslogs driver) with container 'app' whose secrets are WHOLE -> <secret-arn> and JUST_KEY -> <secret-arn>:PASSWORD:: (positive), and a second task definition using a json-key the secret does not contain (negative).
4. CreateCluster and RunTask both task definitions with an awsvpcConfiguration on a public subnet.
5. Poll DescribeTasks for lastStatus STOPPED on either task.
6. Observe neither task ever settles: the poll runs until the client session budget is exhausted, so the exitCode-0 positive assertion, the awslogs marker-line assertion and the negative task's stopCode "TaskFailedToStart"/stoppedReason assertions are all unreached.
