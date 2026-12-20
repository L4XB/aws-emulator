Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__pipes__sqs.lambda-target-given-queue-target-parameters-rejected lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive
Issue-Key: lambda__pipes__sqs.lambda-target-given-queue-target-parameters-rejected|run#31|AssertionError|assert got == ("ValidationException", _EXPECTED_MESSAGE), f"refusal was {got!r}"
Issue-Key: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive|run#11|Timeout|resp = sqs.receive_message(QueueUrl=result_url, MaxNumberOfMessages=10, WaitTimeSeconds=5)
Issue-Finder-Service: com.amazonaws.pipes#Pipes
Issue-Trace-Services: com.amazonaws.lambda#AWSGirApiService com.amazonaws.pipes#Pipes com.amazonaws.sqs#AmazonSQS
Issue-Commit: 43ed0ed18a022601accb034a35ccdac5f95338f5

# lambda__pipes__sqs: CreatePipe's wrong-target-parameter refusal message appends the target's service name, and a CloudFormation-declared FilterCriteria pipe never reaches a verdict

> _Note: this issue was identified against the code base at commit `43ed0ed18a022601accb034a35ccdac5f95338f5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePipe

## Description
Two net-new root causes in the Pipes surface exercised by the lambda__pipes__sqs checks.

Cause 1 of 2: the ValidationException message for a TargetParameters member that does not belong to the target's service carries an extra service name.
AWS: Smithy (services/service-com-amazonaws-pipes-pipes): CreatePipe models ValidationException (client error, httpError 400) with members `message` and `fieldList` (ValidationExceptionField{name, message}); PipeTargetParameters carries one per-target-type member (LambdaFunctionParameters, SqsQueueParameters, StepFunctionStateMachineParameters, ...). Recorded behaviour: when the member supplied does not match the Target ARN's service, CreatePipe is refused with error code `ValidationException` and the Error.Message is the compact JSON document `{"ValidationErrorFields":[{"Name":"<MemberName>","Message":"Invalid target parameter provided for target."}]}`. Fixed text: the key names `ValidationErrorFields`/`Name`/`Message` and the sentence `Invalid target parameter provided for target.` — it ends at `target.` and names no service. Variable part: `Name`, which is the offending TargetParameters member name taken from the request (here `SqsQueueParameters`).
Emulator: the refusal is raised with the right code but the message reads `{"ValidationErrorFields":[{"Name":"SqsQueueParameters","Message":"Invalid target parameter provided for target lambda."}]}` — the emulator appends the target's service token (` lambda`) to the fixed sentence.
Why: a client that matches, logs or asserts on this refusal message (or a test suite comparing it to AWS's) sees text AWS never emits; the sentence varies per target type in the emulator but is constant in AWS, so any equality or pattern check on it fails.
Fix: the CreatePipe handler's TargetParameters validation in the Pipes service — emit the fixed sentence without the target service suffix (the same formatter also serves UpdatePipe).
Traces: lambda__pipes__sqs.lambda-target-given-queue-target-parameters-rejected.

Cause 2 of 2: a pipe declared in a CloudFormation template with SourceParameters.FilterCriteria and a Lambda target never reaches a verdict — the matching SQS record is not observed at the target within the check's collection window.
AWS: recorded behavior only — AWS::Pipes::Pipe created by a stack with FilterCriteria {"body":{"type":["keep"]}} delivers the matching SQS message to the Lambda target (which forwards the body to a result queue) and drops the non-matching one.
Emulator: the check times out (60.0s) without the matching marker ever appearing on the result queue, so neither the keep assertion nor the drop assertion is reached.
Why: a client deploying a filtered pipe by CloudFormation gets a stack that reports success but a pipe that moves no records, with no error anywhere to explain it.
Hypothesis: the same delivery gap already described for a stack-deployed pipe in open issue 20261212T034911Z-lambda-pipes-sqs-the-under-permissioned-pipe-negative--r2.md ("the stack's positive-control pipe delivers nothing") and for an API-created filtered pipe in 20261217T153253Z-pipes-sqs-a-pipe-created-with-sourceparameters-filtercriteria.md; neither carries this check's replay key, so it is filed here. Note also that this check's collection loop is a fixed 90-second window, which exceeds the replay budget on its own — the timeout alone does not prove where the gap is, only that the verdict is never reached.
Fix: the pipe poller/delivery path in the Pipes service for a pipe created through the CloudFormation AWS::Pipes::Pipe resource, and its FilterCriteria evaluation.
Traces: lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive.

## Evidence
Cause 1 — lambda__pipes__sqs.lambda-target-given-queue-target-parameters-rejected:
Expected: ('ValidationException', '{"ValidationErrorFields":[{"Name":"SqsQueueParameters","Message":"Invalid target parameter provided for target."}]}')
Actual:   ('ValidationException', '{"ValidationErrorFields":[{"Name":"SqsQueueParameters","Message":"Invalid target parameter provided for target lambda."}]}')
AssertionError: refusal was ('ValidationException', '{"ValidationErrorFields":[{"Name":"SqsQueueParameters","Message":"Invalid target parameter provided for target lambda."}]}')

Cause 2 — lambda__pipes__sqs.deploy-pipes-filter-pattern-config-positive:
Expected: the body carrying the "keep" marker arrives on the result queue (and the "drop" one never does).
Actual:   Check timed out after 60.0s; no marker was ever received, so `assert marker_keep in seen_markers` was never reached.

## Steps to Reproduce
Cause 1:
1. Create an SQS source queue, a Lambda function and a pipe role.
2. Call pipes:CreatePipe with Source=<queue ARN>, Target=<function ARN> and TargetParameters={'SqsQueueParameters': {...}}.
3. The call is refused with ValidationException, but the message reads "Invalid target parameter provided for target lambda." instead of "Invalid target parameter provided for target."

Cause 2:
1. cloudformation:CreateStack with a template containing AWS::SQS::Queue (source and result), an IAM role for Lambda and for Pipes, an AWS::Lambda::Function forwarding each record body to the result queue, and an AWS::Pipes::Pipe with SourceParameters={'SqsQueueParameters': {'BatchSize': 1}, 'FilterCriteria': {'Filters': [{'Pattern': '{"body": {"type": ["keep"]}}'}]}} and TargetParameters={'LambdaFunctionParameters': {'InvocationType': 'REQUEST_RESPONSE'}}.
2. Wait for CREATE_COMPLETE, then send {"type":"drop",...} and {"type":"keep",...} to the source queue.
3. Poll the result queue: the "keep" body never arrives.
