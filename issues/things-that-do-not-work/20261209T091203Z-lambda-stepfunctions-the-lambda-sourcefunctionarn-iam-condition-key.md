Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: lambda__stepfunctions.source-function-arn-condition-naming-an-alias-denies-the-function-itself lambda__stepfunctions.start-execution-conditioned-on-source-function-arn-denied-to-a-sibling-function
Issue-Key: lambda__stepfunctions.source-function-arn-condition-naming-an-alias-denies-the-function-itself|run#22|AssertionError|assert admitted["phase"] == "started", (
Issue-Key: lambda__stepfunctions.start-execution-conditioned-on-source-function-arn-denied-to-a-sibling-function|run#36|AssertionError|assert granted["started"] is True, f"the function the condition names was not let in: {granted!r}"
Issue-Commit: 7ba74aaea094ebe3bd6cddb86251483ca8e8d12c

# lambda__stepfunctions: the lambda:SourceFunctionArn IAM condition key is never populated, so every Allow conditioned on it is denied (1 cause)

> _Note: this issue was identified against the code base at commit `7ba74aaea094ebe3bd6cddb86251483ca8e8d12c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartExecution

## Description
Cause 1 of 1: the emulator's IAM authorization does not put `lambda:SourceFunctionArn` into the request context for an AWS API call made by Lambda function code under the function's execution role, so any identity-based statement whose `Condition` tests that key never matches and the call is refused — including for the function the condition names. Failing checks: lambda__stepfunctions.source-function-arn-condition-naming-an-alias-denies-the-function-itself, lambda__stepfunctions.start-execution-conditioned-on-source-function-arn-denied-to-a-sibling-function.

AWS: Lambda adds `lambda:SourceFunctionArn` to the request context of every AWS API call a function makes with its execution-role credentials, and its value is the function's UNQUALIFIED function ARN (arn:<partition>:lambda:<region>:<account>:function:<name>) — never the alias or version ARN, even when the function was invoked through an alias (https://docs.aws.amazon.com/lambda/latest/dg/permissions-source-function-arn.html). An `Allow` for `states:StartExecution` on the state-machine ARN carrying `Condition: {"ArnEquals": {"lambda:SourceFunctionArn": <unqualified function ARN>}}` therefore matches for the named function (the call succeeds, StartExecution returns 200 with executionArn/startDate) and does not match for any other function sharing the same execution role, nor for a condition value that names an alias ARN. Smithy (sfn): StartExecution models ValidationException/InvalidArn/StateMachineDoesNotExist etc.; an authorization refusal is the service-common AccessDeniedException, HTTP 400, code `AccessDeniedException`. Message fixed text: `User: <caller session ARN> is not authorized to perform: states:StartExecution on resource: <state machine ARN> because no identity-based policy allows the states:StartExecution action` — the variable parts are the assumed-role session ARN of the calling function's execution role and the target state-machine ARN from the request; the role name, session name, account and machine name are per-run values, not part of the template.

Emulator: the conditioned Allow never matches. Both the function the condition names and the function invoked through its alias while gated on its unqualified ARN are refused with code `AccessDeniedException` and the ...no identity-based policy allows the states:StartExecution action message, and no execution is started. The unconditioned `states:DescribeStateMachine` statement in the same policy does take effect (the checks' probe phase passes), which isolates the defect to condition-key evaluation rather than to policy attachment or propagation. Hypothesis: the key is absent from the context, so `ArnEquals` on it evaluates to no-match for every caller.

Why: a client that scopes a cross-service grant with lambda:SourceFunctionArn — the documented way to stop one function from using a shared execution role to reach another function's resources — gets its intended caller denied on the emulator. The policy appears to deny everything, so the grant is untestable: callers cannot distinguish "my condition is wrong" from "the key is unsupported", and the negative half of the control (the sibling function being refused) passes for the wrong reason, masking a real authorization regression.

Fix: the IAM request-context builder / policy-condition evaluator used by the authorizer, and the Lambda invoke path that must stamp the invoked function's unqualified ARN into the credentials' request context (it must strip any alias/version qualifier the invoke used). StartExecution's handler needs no change beyond consulting the fixed evaluation.

Traces: lambda__stepfunctions.source-function-arn-condition-naming-an-alias-denies-the-function-itself (asserted the alias-invoked function gated on its unqualified ARN reaches phase 'started'; got {'phase': 'start', 'code': 'AccessDeniedException', ...}); lambda__stepfunctions.start-execution-conditioned-on-source-function-arn-denied-to-a-sibling-function (asserted started is True for the named function; got {'started': False, 'code': 'AccessDeniedException', ...}).

## Evidence
Expected (AWS): the function whose unqualified ARN the condition names starts the execution — StartExecution returns 200 with an executionArn, the run reaches SUCCEEDED, and only that run is listed. A sibling function under the same role, and a function gated on its ALIAS ARN, are refused with HTTP 400 / `AccessDeniedException` and message `User: <session ARN> is not authorized to perform: states:StartExecution on resource: <state machine ARN> because no identity-based policy allows the states:StartExecution action`.

Actual (emulator), check start-execution-conditioned-on-source-function-arn-denied-to-a-sibling-function:
  AssertionError: the function the condition names was not let in: {'started': False, 'code': 'AccessDeniedException', 'message': 'User: arn:aws:sts::<account>:assumed-role/<shared-role>/<named-function> is not authorized to perform: states:StartExecution on resource: arn:aws:states:<region>:<account>:stateMachine:<machine> because no identity-based policy allows the states:StartExecution action'}

Actual (emulator), check source-function-arn-condition-naming-an-alias-denies-the-function-itself:
  AssertionError: the function gated on its unqualified ARN was refused through its alias: {'phase': 'start', 'code': 'AccessDeniedException', 'message': 'User: arn:aws:sts::<account>:assumed-role/<role>/<function> is not authorized to perform: states:StartExecution on resource: arn:aws:states:<region>:<account>:stateMachine:<machine> because no identity-based policy allows the states:StartExecution action'}

The policy under test (both checks) is an inline role policy with an unconditioned Allow for states:DescribeStateMachine on the machine ARN plus:
  {"Effect": "Allow", "Action": "states:StartExecution", "Resource": "<machine ARN>",
   "Condition": {"ArnEquals": {"lambda:SourceFunctionArn": "<unqualified function ARN>"}}}
The DescribeStateMachine statement is honoured; only the conditioned statement fails to match.

## Steps to Reproduce
1. iam:CreateRole a Lambda execution role trusting lambda.amazonaws.com.
2. iam:CreateRole a role trusting states.amazonaws.com and sfn:CreateStateMachine a one-state Pass machine with it.
3. iam:PutRolePolicy on the Lambda role: Allow states:DescribeStateMachine on the machine ARN (no condition) plus Allow states:StartExecution on the machine ARN with Condition {"ArnEquals": {"lambda:SourceFunctionArn": "arn:aws:lambda:<region>:<account>:function:<fn>"}}.
4. lambda:CreateFunction <fn> with that role, whose handler calls states:DescribeStateMachine then states:StartExecution on the machine ARN and returns the error code/message on refusal. Wait for Active.
5. lambda:Invoke <fn>. Expected: DescribeStateMachine succeeds and StartExecution succeeds (an executionArn is returned). Observed: StartExecution is refused with AccessDeniedException / 'no identity-based policy allows the states:StartExecution action'.
6. Variant: create a second function on the same role (not named by the condition) and invoke it — it must be refused (it is, but for the wrong reason). Variant: publish a version, create alias 'live', gate the policy on the UNQUALIFIED ARN and invoke through the alias — AWS admits it, the emulator refuses it.
