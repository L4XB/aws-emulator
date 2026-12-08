Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.invalid-lambda-response-error
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.invalid-lambda-response-error|run#22|AssertionError|assert code1 == "InvalidLambdaResponseException", (
Issue-Commit: 066a5eff012d0acc091009740aae9ef8cd59d962

# cognito-idp: a malformed Lambda trigger response is reported as UnexpectedLambdaException instead of InvalidLambdaResponseException 'Unrecognizable lambda output'

> _Note: this issue was identified against the code base at commit `066a5eff012d0acc091009740aae9ef8cd59d962`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminCreateUser

## Description
One net-new root cause.

Cause 1 of 1: Cognito user-pool Lambda triggers whose response is structurally invalid are classified as an unexpected invocation failure rather than an invalid trigger response.

AWS: a user-pool trigger that is invoked successfully but returns a response Cognito cannot interpret fails the triggering operation with InvalidLambdaResponseException (HTTP 400). Smithy: AdminCreateUser binds BOTH InvalidLambdaResponseException (errorKind client, httpError 400, doc "This exception is thrown when Amazon Cognito encounters an invalid Lambda response") and UnexpectedLambdaException (errorKind client, httpError 400, doc "This exception is thrown when Amazon Cognito encounters an unexpected exception with Lambda") — they are two distinct, separately modelled error classes, and the two conditions are not interchangeable: UnexpectedLambdaException covers a failure to invoke/complete the trigger (e.g. the recorded socket-timeout class), InvalidLambdaResponseException covers a trigger that answered with an unusable payload. For the PreSignUp trigger returning a non-boolean in response.autoConfirmUser, the recorded message is the fixed text "Unrecognizable lambda output" (no request or state value is interpolated). For the PostConfirmation trigger that corrupts the envelope's userName, the recorded message is the fixed text "Invalid user name. User name in Lambda mismatches the actual username." — again all fixed text, no per-run values. The refusal must not create the user: the subsequent AdminGetUser is refused UserNotFoundException with the fixed message "User does not exist."

Emulator: AdminCreateUser on a pool whose LambdaConfig.PreSignUp points at a function returning response.autoConfirmUser = "not-a-boolean" is refused with error code UnexpectedLambdaException instead of InvalidLambdaResponseException. The check asserts on the code first, so the emulator's accompanying message is not shown; the wrong code alone is the divergence. Because the check stops at this first leg, the same mapping for the other triggers it exercises (PostConfirmation via AdminConfirmSignUp, PreAuthentication via AdminInitiateAuth, CustomMessage, PreTokenGeneration) is left unobserved — one fix to the shared mapping is expected to carry all of them, and the single replay below re-exercises them in sequence.

Why: a client that distinguishes the two modelled errors gets the wrong class. UnexpectedLambdaException reads as a transient Lambda-side invocation failure and is routinely retried; InvalidLambdaResponseException is a deterministic, non-retryable defect in the caller's own trigger code. So a caller whose trigger returns a bad payload retries the call forever instead of surfacing the bug, and never sees the "Unrecognizable lambda output" diagnosis that names the problem.

Fix: the trigger-invocation result handling shared by the user-pool Lambda trigger call sites — classify a successfully-invoked trigger whose response/envelope fails validation as InvalidLambdaResponseException with AWS's per-trigger message text, and reserve UnexpectedLambdaException for invoke/transport failures. Note the open issue 20261128T150754Z-cognito-idp-webauthn-refusals-and-five-residual-divergences.md (Cause 5) covers the WORDING of the UnexpectedLambdaException socket-timeout refusal in the same code path; it does not cover this misclassification, and the suite does not mark this check as owned by it.

Traces: cognito-idp.invalid-lambda-response-error.

## Evidence
Cause 1 — check cognito-idp.invalid-lambda-response-error, check_cognito_idp_invalid_lambda_response_error.py line 294:
  AssertionError: AdminCreateUser (PreSignUp): expected InvalidLambdaResponseException, got UnexpectedLambdaException

Expected (real AWS): error code InvalidLambdaResponseException, HTTP 400, message exactly "Unrecognizable lambda output" (fixed text, no interpolated values); then AdminGetUser for the same username refused UserNotFoundException with message "User does not exist." (fixed text).
Actual (emulator): error code UnexpectedLambdaException for the same AdminCreateUser call.

Positive controls in the check already passed: the identical AdminCreateUser succeeds with no trigger configured, so the refusal is attributable to the trigger response and not to the presence of a trigger.

Unobserved behind this leg (same mapping, same replay): AdminConfirmSignUp with a PostConfirmation trigger that sets envelope userName to an integer must answer InvalidLambdaResponseException with the fixed message "Invalid user name. User name in Lambda mismatches the actual username." while leaving the user CONFIRMED.

## Steps to Reproduce
1. Replay the check id in trace_ids (cognito-idp.invalid-lambda-response-error).
2. Create a Lambda whose handler, when event['triggerSource'] starts with 'PreSignUp', sets event['response']['autoConfirmUser'] = 'not-a-boolean' and returns the event.
3. CreateUserPool (lenient password policy, AutoVerifiedAttributes=['email'], an SmsConfiguration SnsCallerArn), then AddPermission on the function for principal cognito-idp.amazonaws.com scoped to the pool ARN.
4. Control: AdminCreateUser with MessageAction=SUPPRESS and no LambdaConfig — expect success.
5. UpdateUserPool with LambdaConfig={'PreSignUp': <fn arn>}, then AdminCreateUser for a fresh username with MessageAction=SUPPRESS.
6. Observe the error code: AWS answers InvalidLambdaResponseException (400) with message "Unrecognizable lambda output"; the emulator answers UnexpectedLambdaException.
7. Then AdminGetUser for that username — expect UserNotFoundException "User does not exist." (the rejected user must not have been created).
8. UpdateUserPool with LambdaConfig={} and repeat the AdminCreateUser — expect success. Continue the check to exercise the PostConfirmation / PreAuthentication / CustomMessage / PreTokenGeneration legs that the first failure masks.
