Issue-Source: trace-sweep-divergence
Issue-Trace: admin-mfa-preference-after-pool-deletion
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: admin-mfa-preference-after-pool-deletion cognito-idp-mfa-preference-unconfirmed-user
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp|AdminSetUserMFAPreference|2xx->4xx|$
Issue-Key: cognito-idp|AdminSetUserMFAPreference|2xx->4xx|status
Issue-Key: cognito-idp|AdminGetUser|2xx->2xx|$.PreferredMfaSetting
Issue-Key: cognito-idp|AdminGetUser|2xx->2xx|$.UserMFASettingList
Issue-Commit: 0f1fc9bc883beb03e0a7ebb57f30326f88db895b

# cognito-idp: AdminSetUserMFAPreference refuses SMS_MFA for a missing delivery config and AdminGetUser never reports the preference

> _Note: this issue was identified against the code base at commit `0f1fc9bc883beb03e0a7ebb57f30326f88db895b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminSetUserMFAPreference

## Description
2 net-new root causes in the cognito-idp service, both on the admin MFA-enrolment path, grounded in two wire divergence clusters the replay report marks neither ALREADY FILED nor OWNED. Causes are numbered below and BOTH must be closed before this issue is submitted as fixed. Smithy citations are from services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json.

=== Cause 1 of 2: AdminSetUserMFAPreference refuses a request AWS accepts, with InvalidParameterException 'User does not have delivery config set to turn on SMS_MFA'. ===
AWS: Smithy AdminSetUserMFAPreference input carries Username (@required, UsernameType, @length 1..128, @pattern ^[\p{L}\p{M}\p{S}\p{N}\p{P}]+$, @sensitive), UserPoolId (@required, @pattern ^[\w-]+_[0-9a-zA-Z]+$) and SMSMfaSettings -> SMSMfaSettingsType {Enabled: boolean, PreferredMfa: boolean}. The output shape AdminSetUserMFAPreferenceResponse has NO members, so a success is HTTP 200 with an empty JSON body ({}). Modeled client errors are InvalidParameterException (400), OperationNotEnabledException (400), PasswordResetRequiredException (400), UserNotConfirmedException (400), NotAuthorizedException (403), ResourceNotFoundException (404) and UserNotFoundException (404). Recorded behavior: writing the per-user preference SMSMfaSettings{Enabled:true,PreferredMfa:true} is accepted with 200 and an empty body — including for a user who is not yet confirmed (fixture cognito-idp-mfa-preference-unconfirmed-user) — i.e. AWS does not gate the per-user MFA-preference write on the pool having an SMS delivery configuration. The requirement here is the accept: HTTP 200, body {}.
Emulator: answers HTTP 400 with __type 'InvalidParameterException' and message 'User does not have delivery config set to turn on SMS_MFA' (that message is entirely fixed text — it has no variable part filled from the request or from state), so the preference is never written. Hypothesis: the handler applies a pool-level SMS-delivery precondition at the per-user preference write; on AWS that precondition belongs to the pool-level MFA configuration / sign-in path, not to AdminSetUserMFAPreference.
Why: a client enrolling a user in SMS MFA through the admin API gets a hard 400 for a request AWS accepts, so admin-driven MFA enrolment is impossible and every later read of that user's MFA state is empty. Error-handling code keyed on InvalidParameterException takes a refusal branch AWS never reaches.
Fix: AdminSetUserMFAPreference's handler precondition / input validation (the gate must not be evaluated here), plus the per-user MFA state write it should perform on the success path.
Traces: admin-mfa-preference-after-pool-deletion#task#3, cognito-idp-mfa-preference-unconfirmed-user#task#4.

=== Cause 2 of 2: AdminGetUser omits PreferredMfaSetting and UserMFASettingList for a user whose MFA preference is set. ===
AWS: Smithy AdminGetUserResponse carries Username (@required), UserAttributes, UserCreateDate, UserLastModifiedDate, Enabled, UserStatus, MFAOptions, PreferredMfaSetting (StringType) and UserMFASettingList (UserMFASettingListType, a list of strings). Once a user's MFA preference has been established, AdminGetUser answers 200 with PreferredMfaSetting naming the preferred method and UserMFASettingList listing the enabled methods — for an SMS-preferred user, PreferredMfaSetting 'SMS_MFA' and UserMFASettingList ['SMS_MFA']. The member names and the method tokens are the requirement; which methods appear is whatever the preceding preference write established, not this recording's particular user.
Emulator: answers 200 but both members are absent from the body (each reads None), so the response is indistinguishable from a user with no MFA at all.
Why: a client rendering a user's security settings, or picking a default sign-in challenge from the enrolled methods, concludes the user has no MFA configured and either hides MFA management or routes sign-in without a challenge AWS would require.
Fix: AdminGetUser's response serializer plus the per-user MFA state it reads (the preference written by (Admin)SetUserMFAPreference must be observable here). The open issue 'cognito-idp: response payloads diverge — read paths omit or misreport pool, client, domain and MFA state' (20261102T111936Z-cognito-idp-response-payloads-diverge-read-paths-omit.md) owns the same omission on GetUserAuthFactors (its cause 4) but neither names AdminGetUser nor carries these replay keys, so it does not cover this cause.
Traces: admin-mfa-preference-after-pool-deletion#task#4, cognito-idp-mfa-preference-unconfirmed-user#task#5.

## Evidence
Cause 1 — AdminSetUserMFAPreference, admin-mfa-preference-after-pool-deletion#task#3 (also cognito-idp-mfa-preference-unconfirmed-user#task#4): status expected 200, got 400; body $ expected {} , got {'__type': 'InvalidParameterException', 'message': 'User does not have delivery config set to turn on SMS_MFA'}. Divergence key service=cognito-idp|AdminSetUserMFAPreference|status=200->400|keys=$,status.

Cause 2 — AdminGetUser, admin-mfa-preference-after-pool-deletion#task#4 (also cognito-idp-mfa-preference-unconfirmed-user#task#5), 200->200: $.PreferredMfaSetting missing (expected 'SMS_MFA', got None); $.UserMFASettingList missing (expected ['SMS_MFA'], got None). Divergence key service=cognito-idp|AdminGetUser|status=200->200|keys=$.PreferredMfaSetting,$.UserMFASettingList.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: replay fixture admin-mfa-preference-after-pool-deletion step task#3 — AdminSetUserMFAPreference with SMSMfaSettings{Enabled:true,PreferredMfa:true} for the pool's user. Expect HTTP 200 with body {}; observe HTTP 400 InvalidParameterException 'User does not have delivery config set to turn on SMS_MFA'. Same refusal at cognito-idp-mfa-preference-unconfirmed-user step task#4, where the target user is unconfirmed and AWS still accepts.
3. Cause 2: replay the same fixture's step task#4 — AdminGetUser for that user — and inspect the 200 body for PreferredMfaSetting and UserMFASettingList. Both are absent. Same at cognito-idp-mfa-preference-unconfirmed-user step task#5.
4. Compare each response status, __type, message and body member-by-member against the recorded response.
