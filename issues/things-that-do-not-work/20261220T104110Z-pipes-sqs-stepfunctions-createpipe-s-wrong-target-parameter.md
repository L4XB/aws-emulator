Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pipes__sqs__stepfunctions.pipes-state-machine-target-given-lambda-parameters-rejected
Issue-Key: pipes__sqs__stepfunctions.pipes-state-machine-target-given-lambda-parameters-rejected|run#30|AssertionError|assert refusal == ("ValidationException", expected_message), (
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.pipes#Pipes com.amazonaws.sfn#AWSStepFunctions com.amazonaws.sqs#AmazonSQS
Issue-Commit: 43ed0ed18a022601accb034a35ccdac5f95338f5

# pipes__sqs__stepfunctions: CreatePipe's wrong-target-parameter refusal appends the target's service name to the message

> _Note: this issue was identified against the code base at commit `43ed0ed18a022601accb034a35ccdac5f95338f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Cause 1 of 1: the ValidationException message for a TargetParameters member that does not belong to the target's service carries an extra service name.

AWS: Smithy (services/service-com-amazonaws-pipes-pipes): CreatePipe models ValidationException (client error, httpError 400) with `message` and `fieldList` (ValidationExceptionField{name, message}); PipeTargetParameters carries one per-target-type member, so StepFunctionStateMachineParameters is the only block valid for a state-machine Target. Recorded behaviour: CreatePipe with LambdaFunctionParameters on a Target that is a Step Functions state machine ARN is refused with error code `ValidationException` and Error.Message equal to the compact JSON document `{"ValidationErrorFields":[{"Name":"<MemberName>","Message":"Invalid target parameter provided for target."}]}`. Fixed text: the key names and the sentence `Invalid target parameter provided for target.`, which ends at `target.` and names no service. Variable part: `Name`, the offending TargetParameters member from the request (here `LambdaFunctionParameters`).

Emulator: the call is now refused with the right code, but the message is `{"ValidationErrorFields":[{"Name":"LambdaFunctionParameters","Message":"Invalid target parameter provided for target states."}]}` — the target's service token (` states`) is appended to the fixed sentence.

Why: a client matching, logging or asserting on this refusal gets text AWS never emits, and the sentence it sees varies with the target type where AWS's is constant, so any equality or pattern check against AWS's message fails.

Fix: the CreatePipe handler's TargetParameters validation in the Pipes service — build the message from the fixed sentence and the offending member name only, with no target-service suffix (the same formatter also serves UpdatePipe).

Note: open issue 20261216T220230Z-pipes-sqs-stepfunctions-createpipe-accepts-lambdafunctionparameters-for-a.md covers the earlier state of this check (the call was ACCEPTED with HTTP 200). The call is now refused, so that issue's replay key no longer matches and the suite did not mark this check as owned; this issue records the remaining divergence, which is the message wording only.

Traces: pipes__sqs__stepfunctions.pipes-state-machine-target-given-lambda-parameters-rejected.

## Evidence
Expected: ('ValidationException', '{"ValidationErrorFields":[{"Name":"LambdaFunctionParameters","Message":"Invalid target parameter provided for target."}]}')
Actual:   ('ValidationException', '{"ValidationErrorFields":[{"Name":"LambdaFunctionParameters","Message":"Invalid target parameter provided for target states."}]}')
AssertionError: CreatePipe with LambdaFunctionParameters on a state machine target gave ('ValidationException', '{"ValidationErrorFields":[{"Name":"LambdaFunctionParameters","Message":"Invalid target parameter provided for target states."}]}')

## Steps to Reproduce
1. Create an SQS queue, a Step Functions state machine and a pipe role.
2. Call pipes:CreatePipe with Source=<queue ARN>, Target=<state machine ARN> and TargetParameters={'LambdaFunctionParameters': {'InvocationType': 'FIRE_AND_FORGET'}}.
3. Read the ClientError: the code is ValidationException (correct) but Error.Message ends in "...provided for target states." where AWS ends it at "...provided for target."
