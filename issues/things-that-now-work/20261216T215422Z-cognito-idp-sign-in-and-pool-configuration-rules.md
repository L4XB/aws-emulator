Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.admin-password-failures-lock-out-the-public-password-flow-rejected cognito-idp.user-password-auth-lockout-refuses-the-right-password-until-it-lifts cognito-idp.select-challenge-password-failures-lock-out-every-password-flow cognito-idp.custom-auth-wrong-answers-refused-without-locking-out-the-user cognito-idp.complete-web-authn-registration-passkey-outside-es256-rs256-rejected cognito-idp.complete-webauthn-registration-foreign-rp-id-hash-rejected cognito-idp.mfa-config-and-threat-protection-tier-rejected-combinations cognito-idp.sign-up-with-attribute-outside-client-write-attributes-rejected cognito-idp.unverified-second-totp-secret-rejected-at-sign-in-challenge cognito-idp.user-auth-sms-otp-wrong-code-rejected-while-the-delivered-code-signs-in cognito-idp.select-challenge-password-srp-answer-rejected-after-client-drops-user-auth cognito-idp.essentials-threat-protection-rejected-while-lite-accepts-it-and-update-keeps-tier cognito-idp.user-pool-with-prefix-domain-delete-refused-until-domain-deleted
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.admin-password-failures-lock-out-the-public-password-flow-rejected|_lock_out#13|AssertionError|raise AssertionError(f"no lockout held 5 s in {budget_s}s: {answers!r}")
Issue-Key: cognito-idp.user-password-auth-lockout-refuses-the-right-password-until-it-lifts|_lock_out#9|AssertionError|raise AssertionError(f"no lockout held 5 s in {budget_s}s: {answers!r}")
Issue-Key: cognito-idp.select-challenge-password-failures-lock-out-every-password-flow|_lock_out#8|AssertionError|raise AssertionError(f"no lockout held 5 s in {budget_s}s: {answers!r}")
Issue-Key: cognito-idp.custom-auth-wrong-answers-refused-without-locking-out-the-user|_lock_out#21|AssertionError|raise AssertionError(f"no lockout held 5 s in {budget_s}s: {answers!r}")
Issue-Key: cognito-idp.complete-web-authn-registration-passkey-outside-es256-rs256-rejected|_refused#17|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {got!r}")
Issue-Key: cognito-idp.complete-webauthn-registration-foreign-rp-id-hash-rejected|run#22|AssertionError|assert got == expected, (
Issue-Key: cognito-idp.mfa-config-and-threat-protection-tier-rejected-combinations|_refusal#13|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: cognito-idp.sign-up-with-attribute-outside-client-write-attributes-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: keys {sorted(result)!r}")
Issue-Key: cognito-idp.unverified-second-totp-secret-rejected-at-sign-in-challenge|_refusal#6|AssertionError|raise AssertionError(f"the call was expected to be refused, but it returned {got!r}")
Issue-Key: cognito-idp.user-auth-sms-otp-wrong-code-rejected-while-the-delivered-code-signs-in|run#22|AssertionError|raise AssertionError("SMS_OTP was accepted as a first factor on a pool with no SmsConfiguration")
Issue-Key: cognito-idp.select-challenge-password-srp-answer-rejected-after-client-drops-user-auth|_refusal#17|AssertionError|raise AssertionError(f"expected a refusal, got a response with keys {sorted(result)!r}")
Issue-Key: cognito-identity-provider|UpdateUserPool|FeatureUnavailableInTierException
Issue-Key: cognito-identity-provider|CreateUserPoolDomain|InvalidParameterException
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp: sign-in and pool-configuration rules are not enforced — no password lockout, WebAuthn/TOTP/SMS/MFA and tier/domain validations missing (10 causes)

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
InitiateAuth

## Description
Ten net-new root causes where the emulator accepts a request AWS refuses (or refuses one AWS accepts). (Related open issue 20261216T191428Z-cognito-idp-createuserpool-and-createuserpoolclient-accept-invalid-parameters.md covers other create-time validations; none of the checks below are listed as owned.)

Cause 1 of 10: failed password attempts never lock the account.
AWS: repeated wrong passwords lock the user out — once the attempt threshold is crossed every password-based sign-in (InitiateAuth USER_PASSWORD_AUTH, AdminInitiateAuth ADMIN_USER_PASSWORD_AUTH, USER_AUTH SELECT_CHALLENGE/PASSWORD, SRP) is refused with NotAuthorizedException 'Password attempts exceeded' for the lockout window, and even the CORRECT password is refused until it lifts; a wrong custom-auth answer does not lock the user out.
Emulator: no lockout ever holds — in a 120 s loop every attempt kept answering ('NotAuthorizedException', 'Incorrect username or password.'), the correct password keeps working, and the lockout state is never entered.
Why: a client cannot exercise or test brute-force protection, and 'Password attempts exceeded' — a distinct error a client must handle (back off, surface a lockout message) — is never produced.
Fix: the password-verification path's failed-attempt counter and lockout state (shared by InitiateAuth, AdminInitiateAuth and the SELECT_CHALLENGE/PASSWORD answer).
Traces: cognito-idp.admin-password-failures-lock-out-the-public-password-flow-rejected, cognito-idp.user-password-auth-lockout-refuses-the-right-password-until-it-lifts, cognito-idp.select-challenge-password-failures-lock-out-every-password-flow, cognito-idp.custom-auth-wrong-answers-refused-without-locking-out-the-user.

Cause 2 of 10: CompleteWebAuthnRegistration accepts a passkey whose algorithm is outside ES256/RS256.
AWS: the credential's COSE algorithm must be one the pool's creation options asked for (ES256/RS256); anything else is refused with WebAuthnCredentialNotSupportedException (Smithy: CompleteWebAuthnRegistration errors include WebAuthnCredentialNotSupportedException, httpError 400) and no passkey is stored.
Emulator: the call answers 200 and registers the credential.
Fix: the CompleteWebAuthnRegistration attestation validation.
Traces: cognito-idp.complete-web-authn-registration-passkey-outside-es256-rs256-rejected.

Cause 3 of 10: the relying-party mismatch message is wrong.
AWS: a credential whose rpIdHash is another relying party is refused with WebAuthnRelyingPartyMismatchException "Credential's relying party id does not match with the configured value".
Emulator: the same code with 'The credential is associated with a different relying party ID than the user pool relying party ID'.
Fix: the WebAuthn rp-id check's message.
Traces: cognito-idp.complete-webauthn-registration-foreign-rp-id-hash-rejected.

Cause 4 of 10: SetUserPoolMfaConfig accepts a factor configuration with MfaConfiguration OFF.
AWS: configuring a factor while turning MFA off is refused with InvalidParameterException "Invalid MFA configuration given, can't turn off MFA and configure an MFA together." (Smithy: SetUserPoolMfaConfig errors include InvalidParameterException, httpError 400).
Emulator: the call succeeded, answering {'SoftwareTokenMfaConfiguration': {'Enabled': True}, 'MfaConfiguration': 'OFF'}.
Fix: SetUserPoolMfaConfig's combination validation.
Traces: cognito-idp.mfa-config-and-threat-protection-tier-rejected-combinations.

Cause 5 of 10: SignUp accepts an attribute outside the app client's WriteAttributes.
AWS: a SignUp naming an attribute the client may not write is refused (NotAuthorizedException/InvalidParameterException per the client's write-attribute list) and no user is created.
Emulator: SignUp succeeded, returning ['ResponseMetadata', 'Session', 'UserConfirmed', 'UserSub'].
Fix: SignUp's per-client write-attribute authorization.
Traces: cognito-idp.sign-up-with-attribute-outside-client-write-attributes-rejected.

Cause 6 of 10: an unverified replacement TOTP secret is accepted at the sign-in challenge.
AWS: AssociateSoftwareToken issues a new secret that only becomes usable once VerifySoftwareToken confirms it; a code from an unverified second secret is refused at SOFTWARE_TOKEN_MFA (NotAuthorizedException/CodeMismatchException), and the previously verified secret stays in force.
Emulator: the challenge answer succeeded and returned a full AuthenticationResult with tokens.
Fix: the software-token store — an unverified secret must not be accepted as a sign-in factor.
Traces: cognito-idp.unverified-second-totp-secret-rejected-at-sign-in-challenge.

Cause 7 of 10: SMS_OTP is offered/accepted as a first factor on a pool with no SmsConfiguration.
AWS: a pool without SmsConfiguration cannot deliver SMS, so SMS_OTP is not a usable first factor and the attempt is refused.
Emulator: SMS_OTP was accepted as a first factor on a pool with no SmsConfiguration.
Fix: the USER_AUTH available-challenge computation (gate SMS_OTP on the pool's SMS configuration).
Traces: cognito-idp.user-auth-sms-otp-wrong-code-rejected-while-the-delivered-code-signs-in.

Cause 8 of 10: a SELECT_CHALLENGE PASSWORD_SRP answer still works after the client drops ALLOW_USER_AUTH.
AWS: once the app client no longer enables USER_AUTH, an outstanding choice-based session is refused.
Emulator: the answer returned a response with keys ['ChallengeName', 'ChallengeParameters', 'ResponseMetadata', 'Session'] instead of a refusal.
Fix: the SELECT_CHALLENGE answer path's re-check of the client's current ExplicitAuthFlows.
Traces: cognito-idp.select-challenge-password-srp-answer-rejected-after-client-drops-user-auth.

Cause 9 of 10: UpdateUserPool refuses threat protection on the LITE tier.
AWS: threat protection (UserPoolAddOns.AdvancedSecurityMode AUDIT/ENFORCED) is accepted on LITE at create and update and reads back; it is the ESSENTIALS tier that refuses it with FeatureUnavailableInTierException 'The following features need to be disabled for the ESSENTIALS pricing tier configured: Threat Protection' (Smithy: UpdateUserPool errors include FeatureUnavailableInTierException, httpError 403). The fixed text is 'The following features need to be disabled for the <tier> pricing tier configured: ' and the feature list; the tier name comes from the request.
Emulator: UpdateUserPool(UserPoolTier='LITE', UserPoolAddOns={'AdvancedSecurityMode':'ENFORCED'}) raises FeatureUnavailableInTierException 'The following features need to be disabled for the LITE pricing tier configured: Threat Protection' — the tier gate is inverted.
Fix: the UpdateUserPool/CreateUserPool tier-feature matrix.
Traces: cognito-idp.essentials-threat-protection-rejected-while-lite-accepts-it-and-update-keeps-tier.

Cause 10 of 10: CreateUserPoolDomain refuses a ManagedLoginVersion outside [1,2].
AWS: ManagedLoginVersion is an unconstrained integer in the model (Smithy: CreateUserPoolDomain.ManagedLoginVersion -> WrappedIntegerType, no range trait); a domain asked for at version 3 or 0 is CREATED and answers ManagedLoginVersion 1, and DescribeUserPoolDomain reads version 1.
Emulator: InvalidParameterException 'ManagedLoginVersion must be one of [1, 2], not 3.' — the domain is never created, so the whole pool/domain lifecycle (including DeleteUserPool being refused while a domain exists) is unreachable.
Fix: the CreateUserPoolDomain handler's ManagedLoginVersion handling (normalize to 1 rather than refuse).
Traces: cognito-idp.user-pool-with-prefix-domain-delete-refused-until-domain-deleted.

## Evidence
1: 'no lockout held 5 s in 120.0s: [('NotAuthorizedException', 'Incorrect username or password.'), ... x many]' in four separate flows. 2: 'the call was expected to be refused but returned {... HTTPStatusCode: 200 ...}'. 3: got ('WebAuthnRelyingPartyMismatchException', 'The credential is associated with a different relying party ID than the user pool relying party ID'), expected ('WebAuthnRelyingPartyMismatchException', "Credential's relying party id does not match with the configured value"). 4: 'expected a refusal, but the call succeeded: {'SoftwareTokenMfaConfiguration': {'Enabled': True}, 'MfaConfiguration': 'OFF', ...}'. 5: 'expected a refusal, but the call succeeded: keys ['ResponseMetadata', 'Session', 'UserConfirmed', 'UserSub']'. 6: 'the call was expected to be refused, but it returned {... AuthenticationResult: {AccessToken..., IdToken...} ...}'. 7: 'SMS_OTP was accepted as a first factor on a pool with no SmsConfiguration'. 8: 'expected a refusal, got a response with keys ['ChallengeName', 'ChallengeParameters', 'ResponseMetadata', 'Session']'. 9: botocore.errorfactory.FeatureUnavailableInTierException on UpdateUserPool: 'The following features need to be disabled for the LITE pricing tier configured: Threat Protection'. 10: botocore.errorfactory.InvalidParameterException on CreateUserPoolDomain: 'ManagedLoginVersion must be one of [1, 2], not 3.'

## Steps to Reproduce
1. Create a pool with a user and a password client; submit many wrong passwords through InitiateAuth USER_PASSWORD_AUTH / AdminInitiateAuth / SELECT_CHALLENGE PASSWORD and observe the correct password still works and 'Password attempts exceeded' never appears. 2. StartWebAuthnRegistration then CompleteWebAuthnRegistration with a credential using an algorithm other than ES256/RS256 (accepted), and with an rpIdHash of 'example.org' (message differs). 3. SetUserPoolMfaConfig(MfaConfiguration='OFF', SoftwareTokenMfaConfiguration={'Enabled': True}) (accepted). 4. SignUp naming an attribute outside the client's WriteAttributes (accepted). 5. Verify a TOTP secret, AssociateSoftwareToken for a second secret WITHOUT verifying it, and answer SOFTWARE_TOKEN_MFA with a code from the second secret (accepted). 6. InitiateAuth USER_AUTH on a pool with no SmsConfiguration and select SMS_OTP (accepted). 7. Open a SELECT_CHALLENGE session, remove ALLOW_USER_AUTH from the client, then answer PASSWORD_SRP (accepted). 8. UpdateUserPool(UserPoolTier='LITE', UserPoolAddOns={'AdvancedSecurityMode':'ENFORCED'}) (refused). 9. CreateUserPoolDomain(..., ManagedLoginVersion=3) (refused instead of answering version 1).
