Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.complete-webauthn-registration-challenge-replay-rejected cognito-idp.derived-token-actor-on-impersonation-only-client-rejected
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.complete-webauthn-registration-challenge-replay-rejected|_error_code#19|AssertionError|raise AssertionError(f"expected the call to be rejected, but it SUCCEEDED and returned {result!r}")
Issue-Key: cognito-idp.derived-token-actor-on-impersonation-only-client-rejected|run#26|AssertionError|assert delegated.get("act") == expected_act, (
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: a581af116b07bad1fb358ac3bab13ec6f20042ed

# cognito-idp: 2 net-new causes — a consumed WebAuthn registration challenge can be replayed to enroll a second passkey, and the delegated token's act claim omits iss and token_type

> _Note: this issue was identified against the code base at commit `a581af116b07bad1fb358ac3bab13ec6f20042ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CompleteWebAuthnRegistration

## Description
Two independent root causes in cognito-idp. Each must be closed before this issue is resubmitted.

Cause 1 of 2: CompleteWebAuthnRegistration does not consume the registration challenge, so the same challenge can be replayed.
Failing check: cognito-idp.complete-webauthn-registration-challenge-replay-rejected.
AWS: the challenge in the CredentialCreationOptions that StartWebAuthnRegistration returns is single-use. The first CompleteWebAuthnRegistration that presents a credential built over that challenge succeeds (HTTP 200, empty body) and registers exactly one passkey. A second CompleteWebAuthnRegistration that reuses the same challenge value — even with a distinct raw credential id and key pair — is refused with HTTP 400 WebAuthnChallengeNotFoundException and the message "The challenge does not exist or has expired" (Smithy: CompleteWebAuthnRegistration declares WebAuthnChallengeNotFoundException, errorKind client, httpError 400; the message is that error class's fixed text and has no variable part). ListWebAuthnCredentials still returns one credential after the refusal.
Emulator: the replayed call returns HTTP 200 with an empty JSON body and no error, i.e. the challenge is still outstanding after it was spent. The check's helper raises on the unexpected success rather than on a code mismatch, which is why it reads as a 200 with content-length 2.
Why: a captured challenge can be replayed indefinitely to enroll arbitrary attacker-controlled passkeys on the victim's account, and every passkey enrolled this way is a first-factor sign-in credential. A client that tests the replay refusal, or that counts registered credentials, also sees state AWS never produces.
Fix: the CompleteWebAuthnRegistration handler and the WebAuthn challenge state — mark the challenge consumed (or delete it) on the first successful completion, and refuse any later completion naming it with WebAuthnChallengeNotFoundException / "The challenge does not exist or has expired". The open issue 20261218T145730Z-cognito-idp-multi-step-flows-stall-webauthn-registration.md reports the registration challenge being LOST between Start and Complete; that is the opposite failure and does not carry this check's replay key.

Cause 2 of 2: GetDerivedToken's delegated token carries an act claim holding only sub — the actor's iss and token_type are missing.
Failing check: cognito-idp.derived-token-actor-on-impersonation-only-client-rejected.
AWS: once an app client allows ALLOW_TOKEN_EXCHANGE_DELEGATION, GetDerivedToken with SubjectToken/SubjectTokenType plus ActorToken/ActorTokenType issues a token whose sub is the subject's and whose act claim is an object naming the acting party with three members: sub (the actor token's sub), iss (the actor token's iss) and token_type (the RFC 8693 token-type URN for ActorTokenType — urn:ietf:params:oauth:token-type:access_token for ACCESS_TOKEN). Smithy models GetDerivedToken's ActorToken/ActorTokenType inputs and its required IssuedToken/IssuedTokenType outputs; the act claim's membership is recorded behavior only.
Emulator: the issued token's act claim is {"sub": "<actor sub>"} — iss and token_type are absent. The exchange itself succeeds and the subject's sub is correct, so only the actor description is wrong.
Why: a resource server that authorizes delegation by inspecting act (RFC 8693 §4.1) cannot tell which issuer vouched for the acting party, nor what class of token it presented. It therefore accepts an actor from any issuer, or rejects a valid delegation because the claim it keys on is not there.
Fix: the GetDerivedToken handler's claim builder — populate act with the actor token's sub and iss and the token-type URN derived from ActorTokenType. The open issue 20261216T191428Z-cognito-idp-getderivedtoken-token-exchange-is-unreachable-behind.md reports GetDerivedToken being unreachable behind an auth refusal; this check reaches the operation and gets a malformed claim, and that issue does not carry its replay key.

## Evidence
Cause 1 — check cognito-idp.complete-webauthn-registration-challenge-replay-rejected, line 72 via _error_code:
  AssertionError: expected the call to be rejected, but it SUCCEEDED and returned {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}
  Expected (AWS): HTTP 400, Error.Code 'WebAuthnChallengeNotFoundException', Error.Message 'The challenge does not exist or has expired', and ListWebAuthnCredentials still holding exactly 1 credential.
  Actual (emulator): HTTP 200, empty body, the already-consumed challenge accepted a second, distinct credential.

Cause 2 — check cognito-idp.derived-token-actor-on-impersonation-only-client-rejected, line 141:
  assert delegated.get("act") == expected_act
  AssertionError: actor claim [('sub', 'e52e8e7d-b2bc-4d95-b971-9b7ad6a04e5f')] does not name the actor token
  Expected (AWS): act == {"sub": <actor token sub>, "iss": <actor token iss>, "token_type": "urn:ietf:params:oauth:token-type:access_token"}
  Actual (emulator): act == {"sub": <actor token sub>} only. (The sub value shown is one run's generated id; the requirement is the three members, keyed off the actor token presented in the request.)

## Steps to Reproduce
Cause 1:
1. CreateUserPool UserPoolTier=ESSENTIALS with Policies.SignInPolicy.AllowedFirstAuthFactors=[PASSWORD, WEB_AUTHN]; CreateUserPoolClient with ALLOW_ADMIN_USER_PASSWORD_AUTH/ALLOW_USER_AUTH.
2. SetUserPoolMfaConfig WebAuthnConfiguration={RelyingPartyId: example.com, UserVerification: preferred}.
3. AdminCreateUser + AdminSetUserPassword, AdminInitiateAuth ADMIN_USER_PASSWORD_AUTH -> AccessToken.
4. StartWebAuthnRegistration(AccessToken) -> CredentialCreationOptions; build a credential over its challenge and CompleteWebAuthnRegistration (succeeds; ListWebAuthnCredentials = 1).
5. Build a SECOND credential with a different raw credential id over the SAME challenge and call CompleteWebAuthnRegistration again. The emulator answers 200; AWS refuses 400 WebAuthnChallengeNotFoundException 'The challenge does not exist or has expired'.

Cause 2:
1. CreateUserPool UserPoolTier=ESSENTIALS; CreateUserPoolClient with ExplicitAuthFlows [ALLOW_ADMIN_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH, ALLOW_TOKEN_EXCHANGE_IMPERSONATION] and the OAuth settings.
2. Create two users ('person', 'agent'), sign each in via AdminInitiateAuth to get access tokens.
3. UpdateUserPoolClient adding ALLOW_TOKEN_EXCHANGE_DELEGATION.
4. GetDerivedToken(ClientId, SubjectToken=person token, SubjectTokenType=ACCESS_TOKEN, ActorToken=agent token, ActorTokenType=ACCESS_TOKEN).
5. Base64-decode the IssuedToken payload: act holds only sub; iss and token_type are missing.
