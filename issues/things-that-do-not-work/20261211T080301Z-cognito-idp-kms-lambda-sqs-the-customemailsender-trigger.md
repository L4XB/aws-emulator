Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected
Issue-Key: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected|_code_for#30|AssertionError|raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: cd79dee37406af09beb452b7b006eed74a010dbf

# cognito-idp__kms__lambda__sqs: the CustomEmailSender trigger is never invoked, so the verified-email-alias ConfirmSignUp scenario never gets a real code (1 cause)

> _Note: this issue was identified against the code base at commit `cd79dee37406af09beb452b7b006eed74a010dbf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ConfirmSignUp

## Description
ONE net-new cause, reached by one failing check that the suite report marked neither ALREADY FILED nor OWNED. It is the same mechanism as the already-open 20261025T182751Z-cognito-idp-kms-lambda-sqs-the-email-otp.md, 20261029T175759Z-cognito-idp-kms-lambda-sqs-three-more-real.md and 20261025T062108Z-cognito-idp-two-causes-verifyuserattribute-answers-501-notimplemented.md, but none of those issues carries this check's replay key, so it is filed here.

Cause 1 of 1: a user pool configured with a CustomEmailSender Lambda trigger never invokes that function, so no verification code is ever observable and the whole alias-contention ConfirmSignUp scenario behind it cannot run.

AWS: recorded behavior only for the trigger dispatch (the Smithy model declares only the trigger's shape: LambdaConfig.CustomEmailSender is a CustomEmailLambdaVersionConfigType with required LambdaVersion — documented as "You must use a LambdaVersion of V1_0 with a custom sender function" — and required LambdaArn, alongside LambdaConfig.KMSKeyID). When a pool carries that trigger, every code-bearing message is handed to the function instead of being emailed: Cognito invokes it with triggerSource of the form 'CustomEmailSender_<flow>' ('CustomEmailSender_SignUp' for SignUp, 'CustomEmailSender_ResendCode' for ResendConfirmationCode), userName set to the user, and request.code carrying the code as an AWS Encryption SDK message whose data key is wrapped by the pool's KMSKeyID CMK and which decrypts under the message's own encryption context. The decrypted code is six digits and is the real credential. The scenario this code gates is also modelled: ConfirmSignUp declares AliasExistsException (HTTP 400) — thrown, per the model's own documentation, "when a user tries to confirm the account with an email address or phone number that has already been supplied as an alias for a different user profile" — and ExpiredCodeException (HTTP 400) for a code already spent. In a pool with AliasAttributes=['email'], an unforced ConfirmSignUp with the correct code for an email another user holds as a verified alias is refused AliasExistsException with message 'An account with the email already exists.' (fixed text, no variable part), leaves the confirming user UNCONFIRMED and both users' email/email_verified untouched, and consumes the code, so a retry — even with ForceAliasCreation=true — is refused ExpiredCodeException with 'Invalid code provided, please request a code again.' (fixed text). After ResendConfirmationCode a fresh code with ForceAliasCreation=true confirms the user, moves the alias, and flips the previous holder's email_verified to 'false'.

Emulator: the configured CustomEmailSender function is never invoked. The pool, the CMK, the SQS sink, the execution role, the Lambda (polled to State=Active via the function_active_v2 waiter), the app client and the SignUp call itself all succeed, but nothing is ever delivered to the function's queue: the check's poll (sqs.ReceiveMessage, MaxNumberOfMessages=10, WaitTimeSeconds=10, inside a 240 s budget) sees an empty inbox and fails with 'AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []'. Because there is no code, none of the downstream refusals (AliasExistsException, ExpiredCodeException) nor the forced-alias move is reached at all — they are ungraded, not merely wrong.

Why: with a CustomEmailSender trigger configured, that function is the ONLY place a verification code exists — the pool sends no email and no API returns the code. A client that relies on AWS's behavior wires its code delivery through this trigger; against the emulator it receives nothing, so sign-up confirmation, code resend, password reset and attribute verification are all unreachable, and the alias-contention semantics ConfirmSignUp is specified to enforce can never be exercised.

Fix: the Cognito IDP user-pool trigger dispatch — invoke the pool's configured CustomEmailSender function on every code-bearing flow (SignUp, ResendConfirmationCode, ForgotPassword, GetUserAttributeVerificationCode, the EMAIL_OTP challenge), passing triggerSource/userName and request.code encrypted as an AWS Encryption SDK message under LambdaConfig.KMSKeyID with its encryption context; this in turn requires the Lambda invoke path to actually execute the deployment package. The ConfirmSignUp alias handling and code-consumption behaviour this check grades sits in the ConfirmSignUp handler and the pool's alias/code state, and cannot be observed until the trigger fires.

Traces: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.

## Evidence
Failing check cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected, verdict mismatch.

Expected (AWS): after SignUp on a pool whose LambdaConfig = {'CustomEmailSender': {'LambdaVersion': 'V1_0', 'LambdaArn': <fn>}, 'KMSKeyID': <key ARN>}, the sender function is invoked with triggerSource='CustomEmailSender_SignUp', userName=<the new user> and request.code = an Encryption-SDK-wrapped six-digit code that KMS-decrypts under the pool CMK. Then: ConfirmSignUp(ForceAliasCreation=false) with that code, for an email another user holds as a verified alias, is refused HTTP 400 AliasExistsException / 'An account with the email already exists.'; the user stays UNCONFIRMED; the alias still resolves to the original owner with email_verified='true'; reusing the spent code (even with ForceAliasCreation=true) is refused HTTP 400 ExpiredCodeException / 'Invalid code provided, please request a code again.'; after ResendConfirmationCode (triggerSource='CustomEmailSender_ResendCode') a forced ConfirmSignUp succeeds, the alias resolves to the new user and the previous holder's email_verified becomes 'false'.

Actual (emulator): no invocation at all. The check fails at its first code poll:
  File "check_cognito_idp__kms__lambda__sqs_confirm_sign_up_verified_email_alias_taken_rejected.py", line 329, in sign_up
    got = _code_for(ctx, sqs, kms, queue_url, username, "CustomEmailSender_SignUp")
  File "...", line 155, in _code_for
    raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
  AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []
The empty 'deliveries seen' list proves the queue received nothing from any user or trigger source, and the forwarder function is a bare SendMessage of the event, so an empty queue means it never ran. Every preceding call (CreateKey, CreateQueue, GetQueueAttributes, CreateRole/PutRolePolicy, CreateFunction + function_active_v2 waiter, CreateUserPool with the trigger, AddPermission for cognito-idp.amazonaws.com, CreateUserPoolClient, AdminCreateUser, SignUp) succeeded.

In the quoted messages, 'An account with the email already exists.' and 'Invalid code provided, please request a code again.' are entirely fixed text with no request- or state-derived parts; the user names, email addresses, key/queue/function ARNs and the six-digit code itself are per-run values and are not part of any requirement.

## Steps to Reproduce
Replay cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.

By hand:
1. kms:CreateKey; sqs:CreateQueue and read its QueueArn.
2. iam:CreateRole assumable by lambda.amazonaws.com with sqs:SendMessage on that queue; lambda:CreateFunction (python3.12) whose handler SendMessages json({source: event['triggerSource'], user: event['userName'], code: event['request']['code']}) to the queue; wait for State=Active.
3. cognito-idp:CreateUserPool with AliasAttributes=['email'], AutoVerifiedAttributes=['email'] and LambdaConfig={'CustomEmailSender': {'LambdaVersion': 'V1_0', 'LambdaArn': <fn arn>}, 'KMSKeyID': <key arn>}; lambda:AddPermission for Principal cognito-idp.amazonaws.com with SourceArn=<pool arn>; CreateUserPoolClient.
4. AdminCreateUser(MessageAction='SUPPRESS') with a verified email, then SignUp a different username with that same email.
5. Poll the queue (ReceiveMessage, WaitTimeSeconds=10): against AWS a CustomEmailSender_SignUp delivery arrives whose code decrypts to six digits; against the emulator nothing ever arrives, so no code exists and the ConfirmSignUp alias refusal (AliasExistsException), the spent-code refusal (ExpiredCodeException) and the ResendConfirmationCode + ForceAliasCreation alias move cannot be attempted.
