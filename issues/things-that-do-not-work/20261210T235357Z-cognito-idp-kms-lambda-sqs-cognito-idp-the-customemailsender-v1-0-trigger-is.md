Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected
Issue-Key: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected|_code_for#30|AssertionError|raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 72325fe5bf93983727132db28ab3a625eb61df6e

# cognito-idp: the CustomEmailSender V1_0 trigger is never invoked, so SignUp/ResendConfirmationCode produce no real confirmation code

> _Note: this issue was identified against the code base at commit `72325fe5bf93983727132db28ab3a625eb61df6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SignUp

## Description
Cause 1 of 1: a user pool created with LambdaConfig.CustomEmailSender (LambdaVersion=V1_0, LambdaArn) and LambdaConfig.KMSKeyID never has that function invoked, so no confirmation code is ever delivered and every flow that needs the real code is unreachable. Failing check: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected.

AWS: Smithy (cognito-identity-provider): CreateUserPool input member LambdaConfig -> LambdaConfigType; LambdaConfigType.CustomEmailSender -> CustomEmailLambdaVersionConfigType, documented as "The configuration of a custom email sender Lambda trigger. This trigger routes all email notifications from a user pool to a Lambda function that delivers the message using custom logic"; LambdaConfigType.KMSKeyID -> ArnType, documented as the KMS key "Amazon Cognito uses ... to encrypt codes and temporary passwords sent to" the custom sender triggers. On AWS, SignUp against such a pool synchronously invokes that function with triggerSource = "CustomEmailSender_SignUp" (and ResendConfirmationCode with triggerSource = "CustomEmailSender_ResendCode"), carrying request.code as an AWS Encryption SDK message whose data key is wrapped by the pool's LambdaConfig.KMSKeyID key, so the function can KMS-Decrypt it and recover the 6-digit code. SignUp itself still answers 200.

Emulator: SignUp (and ResendConfirmationCode) answer success, but the configured CustomEmailSender function is never invoked: the function's forwarding target (the SQS queue it sends to) receives nothing within the check's 240 s delivery budget. Replay output: AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen [].

Why: a client that uses a custom email sender to deliver codes (the only way to obtain a code without a mailbox) can never confirm a user. Every behavior gated on holding the real code is therefore unobservable: ConfirmSignUp of an unclaimed email, the AliasExistsException "An account with the email already exists." refusal when the email is another user's verified alias, the code-spend that turns a retry into ExpiredCodeException "Invalid code provided, please request a code again.", and the ForceAliasCreation move of the alias to the new user.

Fix: the user-pool trigger dispatch used by the cognito-idp SignUp and ResendConfirmationCode handlers (the message-delivery path): when the pool's LambdaConfig names a CustomEmailSender, it must invoke that Lambda with the documented triggerSource values and pass the code encrypted under LambdaConfig.KMSKeyID, rather than dropping the notification. Note the generated user names, queue URLs, key ARNs and the code value itself differ per run; the requirement is that the invocation happens and carries a code decryptable with the pool's key.

Related open issues that do NOT cover this check (the suite did not mark it owned by any of them): 20261029T175759Z-cognito-idp-kms-lambda-sqs-three-more-real.md, 20261025T182751Z-cognito-idp-kms-lambda-sqs-the-email-otp.md, 20261023T114649Z-cognito-idp-cognito-user-pool-lambda-triggers-are-not-invoked.md, 20261025T062108Z-cognito-idp-two-causes-verifyuserattribute-answers-501-notimplemented.md.

## Evidence
Expected (AWS): SignUp on a pool whose LambdaConfig.CustomEmailSender is set invokes that function with triggerSource="CustomEmailSender_SignUp" and an encrypted request.code; the function's SQS forward therefore carries a message whose decrypted code is 6 digits. ResendConfirmationCode likewise invokes it with triggerSource="CustomEmailSender_ResendCode".

Actual (emulator): SignUp returns success, no invocation occurs, the queue stays empty for the full 240 s budget. Replay detail:
  File "check_cognito_idp__kms__lambda__sqs_confirm_sign_up_verified_email_alias_taken_rejected.py", line 155, in _code_for
    raise AssertionError(f"no {source} code for the new user arrived; deliveries seen {seen!r}")
  AssertionError: no CustomEmailSender_SignUp code for the new user arrived; deliveries seen []
Because no code is obtainable, the downstream AliasExistsException / ExpiredCodeException / ForceAliasCreation assertions in the same check are never reached.

## Steps to Reproduce
1. KMS CreateKey; SQS CreateQueue; IAM CreateRole allowing lambda.amazonaws.com with sqs:SendMessage on the queue.
2. Lambda CreateFunction (python3.12) whose handler forwards event["triggerSource"], event["userName"] and event["request"]["code"] to the queue; wait function_active_v2.
3. cognito-idp CreateUserPool with AliasAttributes=["email"], AutoVerifiedAttributes=["email"], LambdaConfig={"CustomEmailSender": {"LambdaVersion": "V1_0", "LambdaArn": <fn arn>}, "KMSKeyID": <key arn>}; Lambda AddPermission for principal cognito-idp.amazonaws.com with SourceArn = pool ARN; CreateUserPoolClient.
4. SignUp with ClientId, a new Username, a password and UserAttributes=[{"Name":"email",...}].
5. Poll the queue: on AWS a CustomEmailSender_SignUp delivery arrives whose request.code decrypts (KMS Decrypt of the Encryption SDK message) to a 6-digit code; on the emulator no delivery ever arrives.
Replay: cognito-idp__kms__lambda__sqs.confirm-sign-up-verified-email-alias-taken-rejected
