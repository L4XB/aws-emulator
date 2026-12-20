Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
Issue-Finder-Service: com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ecs__logs__secretsmanager: tasks whose container secrets use a Secrets Manager json-key valueFrom still never settle, so the selector-injection differential reaches no verdict

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTasks

## Description
Cause 1 of 1: the tasks that prove how a `secrets` valueFrom json-key selector is injected never reach a terminal state, so the whole differential — a bare secret ARN injecting the entire JSON document, a '<arn>:<key>::' reference injecting only that key's value, and a reference naming a key the secret lacks stopping the task before it runs — reaches no verdict inside the replay budget.

AWS:      recorded behavior only for the injection itself (the model constrains only the reference shape: RegisterTaskDefinition.containerDefinitions[].secrets[].valueFrom). The recording shows both references round-tripping byte-for-byte and distinctly through DescribeTaskDefinition ({'WHOLE': <secret arn>, 'JUST_KEY': '<secret arn>:PASSWORD::'}); the positive task reaching STOPPED with a container exitCode of 0 after its probe reports a JUST_KEY value exactly as long as the secret's PASSWORD value and a WHOLE value longer than it (the full document); and the negative task — a valueFrom naming a key absent from the secret — reaching STOPPED with stopCode 'TaskFailedToStart', NO container exitCode at all (the container never runs) and a stoppedReason that names the secret or the missing key so an operator can act on it.

Emulator: replay reports 'Error: the check timed out: its process outlived its 60s budget and was killed' — none of that is served. The scenario's graded waits are `_await_stopped(...)` per task, polling DescribeTasks until lastStatus == 'STOPPED' (and, for the positive task, the probe's marker line reaching its CloudWatch Logs stream); the budget is consumed with the tasks un-terminal, so neither the injected values nor the negative task's TaskFailedToStart classification and stoppedReason are ever read. Hypothesis (neither the model nor the recording states it): a task whose container secrets carry a json-key valueFrom never leaves its pre-RUNNING state, so no STOPPED record and no log output ever appear. The successive open issues 20261219T084254Z-ecs-logs-secretsmanager-the-secrets-manager-json-key-4d3bf0.md, 20261218T181405Z-ecs-logs-secretsmanager-tasks-whose-container-secrets-use.md and 20261216T161935Z-ecs-logs-secretsmanager-a-secrets-valuefrom-json-key.md describe this same scenario but do not carry this check's current replay key (the suite marked it neither OWNED nor ALREADY FILED); a triager may merge this with them.

Why:     a client cannot use Secrets Manager json-key references at all: a task configured this way neither runs with the selected value nor reports a start failure, so the difference between 'the selector worked', 'the whole document was injected' and 'the key does not exist' is unobservable, and a deployment that depends on a single secret key hangs with no diagnosis.

Fix:     the ECS task-start secret-resolution path — resolving containerDefinitions[].secrets[].valueFrom (bare ARN vs '<arn>:<json-key>::') into the container environment and settling the task either to a running container or, for a key the secret lacks, to STOPPED with stopCode 'TaskFailedToStart', no exitCode and a stoppedReason naming the secret/key.

Traces:  failing check ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key (verdict mismatch, process killed at the 60 s budget).

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator booted from this checkout: 875/1109 passed, 172 mismatched, 62 errored, bootstrap_signal false. Service heading `### ecs__logs__secretsmanager`: 1/3 (33%), 1 failed (1 unloadable); this check carries no OWNED / ALREADY FILED marker.

[mismatch] ecs__logs__secretsmanager.ecs-secret-json-key-selector-injects-only-that-key
  Expected (AWS): DescribeTaskDefinition echoes {'WHOLE': <arn>, 'JUST_KEY': '<arn>:PASSWORD::'}; the positive task STOPPED with container exitCode 0 and a marker line whose just_key_len equals len(PASSWORD) and whose whole_len is greater; the negative task STOPPED with stopCode 'TaskFailedToStart', no exitCode, and a stoppedReason naming the secret or the missing key.
  Actual (emulator): 'Error: the check timed out: its process outlived its 60s budget and was killed' — the `_await_stopped` polls on DescribeTasks (predicate lastStatus == 'STOPPED') never complete, so no assertion past the task launches is evaluated.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. CreateSecret with a JSON document containing PASSWORD and USERNAME; create a log group and an execution role granted access to the secret and the log group.
3. RegisterTaskDefinition whose container has secrets [{name: 'WHOLE', valueFrom: <secret arn>}, {name: 'JUST_KEY', valueFrom: '<secret arn>:PASSWORD::'}] and a probe command that prints the lengths of both, with awslogs logging.
4. RunTask it and poll DescribeTasks until lastStatus 'STOPPED'. Observed: the task never reaches STOPPED; the run is killed at its budget.
5. (Never reached) assert container exitCode 0 and the marker line's just_key_len == len(PASSWORD) < whole_len; then RunTask a revision whose valueFrom names a key absent from the secret and assert stopCode 'TaskFailedToStart', no exitCode, and a stoppedReason naming the secret or the missing key.
