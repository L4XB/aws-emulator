Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__iam.sms-path-switch-clears-the-other-configuration cognito-idp__iam.sms-role-swap-to-role-without-publish-rejected-until-granted cognito-idp__iam.update-user-pool-omitting-sms-configuration-keeps-the-sms-role cognito-idp__iam.admin-disable-user-unsigned-rejected-until-signed-by-an-iam-user
Issue-Key: cognito-idp__iam.sms-path-switch-clears-the-other-configuration|run#13|AssertionError|assert created == sns_stored, (
Issue-Key: cognito-idp__iam.sms-role-swap-to-role-without-publish-rejected-until-granted|run#19|KeyError|assert swapped["ExternalId"] == external_id and swapped["SnsRegion"] == ctx.region, (
Issue-Key: cognito-idp__iam.update-user-pool-omitting-sms-configuration-keeps-the-sms-role|run#16|AssertionError|assert stored_sms() == (True, external_id), (
Issue-Key: cognito-idp__iam.admin-disable-user-unsigned-rejected-until-signed-by-an-iam-user|run#22|AssertionError|assert got == expected, f"an unsigned AdminDisableUser answered {got!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp__iam: SmsConfiguration loses SnsRegion and is cleared by an update that omits it, and an unsigned admin call is refused with the wrong error (3 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateUserPool

## Description
Three net-new root causes around a user pool's SMS delivery path and request signing.

Cause 1 of 3: SmsConfiguration is read back without SnsRegion.
AWS: when a pool is created or updated with SmsConfiguration {ExternalId, SnsCallerArn}, the service fills in SnsRegion (the Region of the SNS path, this Region by default), so DescribeUserPool reads back exactly ['ExternalId', 'SnsCallerArn', 'SnsRegion'] (Smithy: UpdateUserPool.SmsConfiguration -> SmsConfigurationType).
Emulator: the pool reads back SMS keys ['ExternalId', 'SnsCallerArn'] — SnsRegion is absent, which also makes a later read raise KeyError for callers that index it.
Why: a client that reads SnsRegion to decide where SMS is sent (or to re-apply the same configuration) gets nothing, and a round-trip of DescribeUserPool -> UpdateUserPool silently drops the Region.
Fix: the SmsConfiguration state/serializer — default and persist SnsRegion.
Traces: cognito-idp__iam.sms-path-switch-clears-the-other-configuration, cognito-idp__iam.sms-role-swap-to-role-without-publish-rejected-until-granted.

Cause 2 of 3: UpdateUserPool omitting SmsConfiguration clears the stored SMS role.
AWS: SmsConfiguration is kept when the update does not name it — the pool keeps its SnsCallerArn/ExternalId.
Emulator: after an update omitting SmsConfiguration the SMS role reads (False, None) — the configuration was dropped.
Why: any unrelated UpdateUserPool (tags, templates, policies) silently disables the pool's SMS delivery, breaking SMS MFA and phone verification.
Fix: the UpdateUserPool handler's merge semantics for SmsConfiguration.
Traces: cognito-idp__iam.update-user-pool-omitting-sms-configuration-keeps-the-sms-role.

Cause 3 of 3: an UNSIGNED admin request is refused with the wrong code and message.
AWS: an AdminDisableUser request carrying no SigV4 Authorization header is refused with MissingAuthenticationTokenException 'Missing Authentication Token'; once signed by an IAM user with the right permission it succeeds.
Emulator: ('AccessDenied', 'Sign the request with the emulator credentials') — a code AWS never returns for a missing signature, with emulator-specific wording.
Why: a client (or an SDK retry/credential-refresh path) keyed on MissingAuthenticationTokenException cannot recognize an unsigned request, and the message leaks the emulator.
Fix: the request-authentication layer's missing-signature refusal for the Cognito user-pool API.
Traces: cognito-idp__iam.admin-disable-user-unsigned-rejected-until-signed-by-an-iam-user.

## Evidence
1: 'after CreateUserPool on the SNS path the pool holds SMS keys ['ExternalId', 'SnsCallerArn'], expected exactly ['ExternalId', 'SnsCallerArn', 'SnsRegion'] with this Region as SnsRegion'; and KeyError: 'SnsRegion' at swapped['SnsRegion']. 2: 'an update omitting SmsConfiguration left the SMS role as (False, None), expected the IAM role ... kept'. 3: got ('AccessDenied', 'Sign the request with the emulator credentials'), expected ('MissingAuthenticationTokenException', 'Missing Authentication Token').

## Steps to Reproduce
1. CreateUserPool with SmsConfiguration={'ExternalId': <id>, 'SnsCallerArn': <role arn>} and DescribeUserPool — SnsRegion is missing. 2. UpdateUserPool on that pool WITHOUT SmsConfiguration and re-read — the SMS role is gone. 3. Send an AdminDisableUser request with no Authorization header and compare the error with MissingAuthenticationTokenException 'Missing Authentication Token'.
