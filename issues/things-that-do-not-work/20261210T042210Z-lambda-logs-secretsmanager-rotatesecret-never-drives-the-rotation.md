Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves
Issue-Key: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves|run#20|Timeout|time.sleep(5.0)
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 67930e20b236f322806ebc1ece299c784b91f667

# lambda__logs__secretsmanager: RotateSecret never drives the rotation function's step protocol, so neither a rejected candidate nor a successful promotion is observable (1 cause)

> _Note: this issue was identified against the code base at commit `67930e20b236f322806ebc1ece299c784b91f667`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RotateSecret

## Description
One root cause. Cause count: 1.

=== Cause 1 of 1: RotateSecret accepts the request but never invokes the configured rotation function, so no rotation step is ever delivered and AWSPENDING/AWSCURRENT never move ===

AWS: Smithy: RotateSecret input members SecretId (required, @length 1..2048), RotationLambdaARN (@length 0..2048), RotationRules, RotateImmediately (boolean); output ARN/Name/VersionId; modeled errors InvalidParameterException, InvalidRequestException, ResourceNotFoundException (400) and InternalServiceError (500). Per the documented rotation contract, RotateSecret with RotateImmediately=true starts a rotation immediately and Secrets Manager invokes the function named by RotationLambdaARN once per step with the event {SecretId, ClientRequestToken, Step}, Step taking the values createSecret, setSecret, testSecret and finishSecret in that order. The function stages its candidate under AWSPENDING in createSecret, and AWSCURRENT only moves to the candidate version when the function performs UpdateSecretVersionStage during finishSecret. Two consequences are gradable only from the data plane: (a) if the function raises in testSecret, the step sequence stops at testSecret, finishSecret is never delivered, AWSCURRENT stays on the pre-rotation version id and GetSecretValue keeps serving the original plaintext, with exactly one version carrying AWSCURRENT; (b) the identical function that does not raise in testSecret does reach finishSecret and AWSCURRENT does move to the version the function generated.

Emulator: nothing is ever invoked. RotateSecret is accepted, but the rotation function's CloudWatch Logs group never receives a single step marker, so FilterLogEvents over /aws/lambda/<fn> never yields createSecret/setSecret/testSecret for either the failing or the control deployment, and GetSecretValue/DescribeSecret keep reporting the original version as the sole AWSCURRENT forever. The check therefore cannot reach its first observation and runs to the suite's cap: 'Check timed out after 60.0s'. The emulator also never advances the staging labels itself, so the absence is total rather than merely the Lambda runtime being unavailable: both the negative (no promotion after a failing testSecret) and the positive control (promotion after a passing testSecret) are unobservable, and a client cannot tell 'the candidate was rejected' from 'rotation never happened'.

Why: a client that relies on AWS's rotation contract gets the safety property inverted in the only way that matters. Against AWS it can prove that an untested credential is never made current and that a working one is; against the emulator every rotation looks like a rejected one, so a rotation pipeline (and any monitoring that waits for AWSCURRENT to move, or that alarms when it does not) can never make progress nor distinguish failure from success. Accepting RotateSecret and then doing nothing is worse than refusing it, because the caller is told the rotation started.

Fix: the RotateSecret handler's step driver in the secretsmanager service — it must invoke the secret's RotationLambdaARN once per step with {SecretId, ClientRequestToken, Step}, stop the sequence at the first step whose invocation fails (never delivering finishSecret, leaving AWSCURRENT and its plaintext untouched and exactly one version staged AWSCURRENT), and let the function's own UpdateSecretVersionStage call on finishSecret move the labels — together with the Lambda invocation path it depends on for a real deployment package.

Related open issues (none of which carries this check's replay key, so none covers it): 20261024T150703Z-lambda-logs-secretsmanager-a-secrets-manager-rotation-never.md, 20261025T022656Z-lambda-logs-secretsmanager-a-rotation-never-replaces-the.md, 20261028T061500Z-secretsmanager-rotatesecret-rotateimmediately-true-never-runs-the-rotation.md and 20261027T052624Z-dynamodb-lambda-s3-secretsmanager-secretsmanager-rotatesecret-never-drives-a-rotation-so-awspending.md describe the same missing step driver from other checks; this entry adds the failing-testSecret negative control and its paired positive control as a replay key.

Traces: lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves.

## Evidence
Failing check lambda__logs__secretsmanager.rotation-with-a-failing-testsecret-step-rejected-and-awscurrent-never-moves reports 'Check timed out after 60.0s'.

Expected (AWS): after RotateSecret(SecretId, RotationLambdaARN=<fail_arn>, RotationRules={AutomaticallyAfterDays:30}, RotateImmediately=True), FilterLogEvents on /aws/lambda/<failing function> shows the ordered step markers createSecret, setSecret, testSecret and never finishSecret; GetSecretValue(SecretId) keeps returning VersionId == the version id CreateSecret returned and the original SecretString; DescribeSecret's VersionIdsToStages maps that version to exactly ['AWSCURRENT'] and exactly one version carries AWSCURRENT, with any candidate carrying only AWSPENDING. Then, with the identical function that does not raise in testSecret, the markers include finishSecret and GetSecretValue returns a NEW VersionId whose SecretString is the value that function generated.

Actual (emulator): no step marker is ever logged for either function — the poll for 'the failing function to reach its testSecret step' never satisfies its predicate — so the check never gets past its first observation and is killed at the 60 s cap. GetSecretValue continues to serve the pre-rotation version indefinitely, and DescribeSecret never shows an AWSPENDING-staged candidate. No status/error-code divergence is involved: RotateSecret itself returns 200 and the divergence is the absent effect.

## Steps to Reproduce
1. secretsmanager CreateSecret(Name=<unique>, SecretString='working-credential-that-must-survive'); record ARN and VersionId.
2. iam CreateRole trusting lambda.amazonaws.com with secretsmanager:DescribeSecret/GetSecretValue/PutSecretValue/UpdateSecretVersionStage on that ARN.
3. lambda CreateFunction twice from the SAME python3.12 package implementing the four-step rotation protocol (print the Step, PutSecretValue with VersionStages=['AWSPENDING'] on createSecret, UpdateSecretVersionStage on finishSecret), differing only in the env var FAIL_ON_TEST=1, which makes testSecret raise; lambda AddPermission for Principal secretsmanager.amazonaws.com with SourceArn=<secret ARN> on both.
4. secretsmanager RotateSecret(SecretId=<ARN>, RotationLambdaARN=<failing function ARN>, RotationRules={'AutomaticallyAfterDays':30}, RotateImmediately=True).
5. logs FilterLogEvents(logGroupName='/aws/lambda/<failing function>', filterPattern='"SIM2REAL_STEP"') and poll: on AWS the markers createSecret, setSecret, testSecret appear and finishSecret never does; on the emulator no event ever appears. Meanwhile GetSecretValue(SecretId=<ARN>) must keep returning the original VersionId and plaintext, and DescribeSecret must show that version as the sole AWSCURRENT.
6. CancelRotateSecret, then RotateSecret with the NON-failing function ARN and RotateImmediately=True: on AWS finishSecret is logged and GetSecretValue returns a new VersionId holding the generated value; on the emulator nothing changes.
