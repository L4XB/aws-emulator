Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves
Issue-Key: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves|run#20|Timeout|time.sleep(5.0)
Issue-Commit: 7f27ffd2b3255d18aaefbcaa6a9dc7566e9dbd0d

# lambda__logs__secretsmanager: the failing-testSecret rotation experiment reaches no verdict — the rotation never progresses within the check budget, so "an untested credential is never made AWSCURRENT" is unobservable

> _Note: this issue was identified against the code base at commit `7f27ffd2b3255d18aaefbcaa6a9dc7566e9dbd0d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RotateSecret

## Description
Cause 1 of 1: a RotateSecret(RotateImmediately=true) whose rotation Lambda raises in the testSecret step produces no observable rotation progress at all, so the whole safety contract it is meant to demonstrate cannot be reached.
AWS: recorded behavior only for the rotation protocol (the Smithy model types the call but states no step sequence): RotateSecret with RotationLambdaARN and RotateImmediately=true invokes the rotation function once per step in the fixed order createSecret, setSecret, testSecret, finishSecret, passing SecretId, ClientRequestToken and Step. When the function raises in testSecret, the cycle STOPS there: finishSecret is never delivered, AWSCURRENT stays on the pre-rotation version id with its original plaintext, exactly one version carries AWSCURRENT, and the candidate keeps only AWSPENDING. The control — the byte-identical function with one environment variable changed so testSecret succeeds — reaches finishSecret and promotes the candidate to AWSCURRENT, with the new plaintext the function generated. Each delivered step is observable as a line in the function's /aws/lambda/<fn> log group.
Emulator: the check is killed at its 60 s cap with no verdict ("Check timed out after 60.0s"). Nothing in the run gets as far as the first assertion about step order or AWSCURRENT: the rotation does not advance through its steps inside the budget, so neither the negative (testSecret raised => no promotion) nor the positive control (testSecret passed => promotion) is ever observed.
Why: a client relying on AWS's behavior trusts that a credential that failed its own testSecret is never served as AWSCURRENT. On this emulator that guarantee is not merely unverified — rotation produces no step deliveries and no stage movement at all, so every rotation-driven credential lifecycle (RDS/Redshift managed rotation, any custom rotation function) silently never happens while RotateSecret itself is accepted.
Fix: the Secrets Manager RotateSecret rotation driver — the component that invokes the configured rotation Lambda per step, advances the AWSPENDING/AWSCURRENT version stages on the step outcome, and stops the cycle when a step invocation fails. Several open issues report the same driver silent for other rotation scenarios — 20261024T150703Z-lambda-logs-secretsmanager-a-secrets-manager-rotation-never.md, 20261025T022656Z-lambda-logs-secretsmanager-a-rotation-never-replaces-the.md and 20261028T061500Z-secretsmanager-rotatesecret-rotateimmediately-true-never-runs-the-rotation.md — none of them carries this check's replay key, so this cause is filed separately and may share their fix.
Traces: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves.

## Evidence
lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves [mismatch]
  Expected (per the check's own assertions, in order): the failing function logs exactly ['createSecret', 'setSecret', 'testSecret'] and never 'finishSecret'; GetSecretValue keeps returning the original VersionId and the original SecretString throughout a 60 s grace window; DescribeSecret shows the original version as the sole AWSCURRENT holder and no AWSPENDING version carrying AWSCURRENT; then the control function (same code, FAIL_ON_TEST unset) logs all four steps and promotes a new AWSCURRENT whose SecretString starts with the marker it generated.
  Actual: Error: Check timed out after 60.0s — the run never reaches the first step-order or AWSCURRENT assertion, so no rotation step and no stage movement was observed at all.

## Steps to Reproduce
Re-run the listed check. Manually: create a secret with a known SecretString; create one IAM role trusted by lambda.amazonaws.com allowing secretsmanager:DescribeSecret/GetSecretValue/PutSecretValue/UpdateSecretVersionStage on that secret; deploy the same python3.12 rotation function TWICE from one source, differing only in the FAIL_ON_TEST environment variable (set on one, unset on the other), and AddPermission for principal secretsmanager.amazonaws.com on both. Call RotateSecret(SecretId, RotationLambdaARN=<failing fn>, RotationRules={AutomaticallyAfterDays: 30}, RotateImmediately=True), then FilterLogEvents on /aws/lambda/<failing fn> for the step markers: expect createSecret, setSecret, testSecret and no finishSecret, with GetSecretValue still returning the original VersionId and plaintext and DescribeSecret showing one AWSCURRENT holder. Then CancelRotateSecret and repeat with the passing function: expect all four steps and a promoted AWSCURRENT carrying the value that function generated.
