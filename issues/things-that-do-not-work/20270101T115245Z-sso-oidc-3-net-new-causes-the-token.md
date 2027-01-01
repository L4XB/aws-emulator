Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sso-oidc.create-token-forged-signature-rejected-though-unsigned-admitted sso-oidc.create-token-with-iam-signature-scoped-to-another-service-rejected sso-oidc.create-token-with-iam-unsigned-request-reaches-refresh-token-lookup
Issue-Shape-Id: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Key: sso-oidc.create-token-forged-signature-rejected-though-unsigned-admitted|run#24|AssertionError|assert got == (403, "InvalidSignatureException", {"message": _MISMATCH}), (
Issue-Key: sso-oidc.create-token-with-iam-signature-scoped-to-another-service-rejected|run#13|AssertionError|assert got == (403, "InvalidSignatureException", {"message": _WRONG_SCOPE}), (
Issue-Key: sso-oidc.create-token-with-iam-unsigned-request-reaches-refresh-token-lookup|run#12|AssertionError|assert got == lookup, f"unsigned request with an unissued refresh token answered {got!r}"
Issue-Finder-Service: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Trace-Services: com.amazonaws.ssooidc#AWSSSOOIDCService
Issue-Commit: db3807ec3bb3e53475b050bf86ccaf2817864f99

# sso-oidc: 3 net-new causes — the /token endpoint never verifies a presented SigV4 signature, dispatches by credential scope instead of route, and refuses unsigned CreateTokenWithIAM before grant validation

> _Note: this issue was identified against the code base at commit `db3807ec3bb3e53475b050bf86ccaf2817864f99`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateToken

## Description
Three independent root causes in the sso-oidc token endpoint's request-authentication layer. All three are exercised against the same POST /token route, but each has its own defect and its own fix.

Cause 1 of 3: a forged (zeroed) SigV4 signature on CreateToken is not rejected.
Failing check: sso-oidc.create-token-forged-signature-rejected-though-unsigned-admitted
AWS: Smithy: CreateToken carries @optionalAuth with an empty auth list (auth: [], optionalAuth: true), so a completely unsigned POST /token is admitted and judged on its grant — the check confirms the emulator gets this half right (an unsigned request for a never-issued deviceCode answers 400 InvalidGrantException). The model says nothing about signature verification for a request that DOES present one; recorded behavior only: when an Authorization: AWS4-HMAC-SHA256 header is present but its Signature= hex does not verify, AWS refuses the call with HTTP 403, header x-amzn-ErrorType: InvalidSignatureException, and body {"message": "The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details."}. That message is entirely fixed text — it has no variable parts.
Emulator: the same request, with the 64-hex signature replaced by 64 zeroes and everything else (credential scope, signed headers, body) unchanged, answers 400 / x-amzn-ErrorType InvalidGrantException with body {"error": "invalid_grant", "error_description": "Invalid device code provided"} — i.e. the presented signature is never validated and the request falls straight through to the device-code grant lookup. A correctly signed request answers the same thing, so signed and forged are indistinguishable.
Why: a client (or a test of a client) that relies on AWS refusing a request signed with the wrong secret key gets a 400 grant error instead of a 403 InvalidSignatureException, so credential-rotation and mis-signing regressions pass silently against the emulator; any code branching on InvalidSignatureException is never reached.
Fix: the sso-oidc request-authentication path for the anonymous /token route — optional auth must mean "verify the signature IF one is presented", not "skip verification", so a presented-but-invalid SigV4 signature short-circuits to 403 InvalidSignatureException before the grant handler runs.

Cause 2 of 3: a CreateTokenWithIAM request whose credential scope names another service's signing name is dispatched to that other service's router instead of refused.
Failing check: sso-oidc.create-token-with-iam-signature-scoped-to-another-service-rejected
AWS: Smithy: sso-oidc's signing name is 'sso-oauth' (the check asserts this from the SDK's own service model) and CreateTokenWithIAM is bound to POST /token?aws_iam=t. Recorded behavior only: a request to that URI signed with VALID credentials whose SigV4 Credential scope names the 'sso' signing name instead is refused HTTP 403, x-amzn-ErrorType: InvalidSignatureException, body {"message": "Credential should be scoped to correct service: 'awsssooidc'. "} — fixed text except for the quoted service name, which is the signing service AWS expected for the endpoint that was addressed (note AWS's trailing space after the period). The control request, identical but scoped to 'sso-oauth', is admitted and answers 400 InvalidGrantException {"error": "invalid_grant", "error_description": "Invalid refresh token provided"} — the emulator gets the control right.
Emulator: the wrong-scope request answers 400 with NO x-amzn-ErrorType header at all and body {"__type": "SerializationException", "message": "missing required header `x-amz-target`"}. Hypothesis: the front door routes the request to a service by the signing name in the Credential scope rather than by the endpoint/URI it was sent to, so the POST /token?aws_iam=t body is handed to the sso protocol handler, which demands an X-Amz-Target header that an sso-oidc REST-JSON request never carries.
Why: the wrong error class, the wrong status semantics and an unmodeled SerializationException leak from a different service; a client that mis-scopes its credentials (a common misconfiguration, since sso and sso-oauth are adjacent signing names) is told its payload is malformed instead of that its credential scope is wrong, and the operation it actually called is never identified. It also means the emulator can serve one service's request out of another service's router.
Fix: the request router/auth layer — select the service from the endpoint and route that was addressed, then validate the SigV4 Credential scope's service against that service's signing name and refuse a mismatch 403 InvalidSignatureException with AWS's credential-scope message.

Cause 3 of 3: an unsigned CreateTokenWithIAM request is refused for missing auth instead of being judged on its grant.
Failing check: sso-oidc.create-token-with-iam-unsigned-request-reaches-refresh-token-lookup
AWS: recorded behavior only (the Smithy model binds no @optionalAuth to CreateTokenWithIAM, so the model does not state this). The recording shows a refresh_token CreateTokenWithIAM request sent with signature_version=UNSIGNED is judged on its grant exactly as a signed one is: an unissued refreshToken answers 400 InvalidGrantException "Invalid refresh token provided", and an absent refreshToken answers 400 InvalidRequestException "Refresh token is required". Both messages are wholly fixed text. The signed variants of both (which the emulator answers correctly) are the control.
Emulator: the unsigned request answers 403 AccessDenied with the message "Sign the request with the emulator credentials" — an emulator-authored error code and an emulator-authored message that no AWS service emits, naming the emulator itself.
Why: a client that reaches this endpoint without credentials (the normal state before a token exists) is told to sign rather than given the OAuth grant error it must branch on; and the refusal text advertises the emulator, so any log or assertion carrying it cannot be replayed against AWS.
Fix: the CreateTokenWithIAM handler's authentication gate — validate the grant (clientId/grantType/refreshToken presence and lookup) ahead of the missing-signature check for this operation, and never serve the emulator-authored "Sign the request with the emulator credentials" text as an AWS error message.

Traces: sso-oidc.create-token-forged-signature-rejected-though-unsigned-admitted (cause 1), sso-oidc.create-token-with-iam-signature-scoped-to-another-service-rejected (cause 2), sso-oidc.create-token-with-iam-unsigned-request-reaches-refresh-token-lookup (cause 3).

## Evidence
Cause 1 — check sso-oidc.create-token-forged-signature-rejected-though-unsigned-admitted, POST /token with Authorization Signature= replaced by 64 '0' chars:
  expected: (403, 'InvalidSignatureException', {'message': 'The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details.'})
  actual:   (400, 'InvalidGrantException', {'error_description': 'Invalid device code provided', 'error': 'invalid_grant'})
  (the unsigned and the correctly signed variants of the same request both answered the expected 400 invalid_grant, so only the forged-signature case diverges)

Cause 2 — check sso-oidc.create-token-with-iam-signature-scoped-to-another-service-rejected, POST /token?aws_iam=t signed with valid credentials scoped to signing name 'sso':
  expected: (403, 'InvalidSignatureException', {'message': "Credential should be scoped to correct service: 'awsssooidc'. "})
  actual:   (400, '', {'__type': 'SerializationException', 'message': 'missing required header `x-amz-target`'})
  (x-amzn-ErrorType absent; control request scoped to 'sso-oauth' answered the expected (400, 'InvalidGrantException', {'error': 'invalid_grant', 'error_description': 'Invalid refresh token provided'}))

Cause 3 — check sso-oidc.create-token-with-iam-unsigned-request-reaches-refresh-token-lookup, CreateTokenWithIAM(clientId=<application ARN>, grantType='refresh_token', refreshToken=<never issued>) via a botocore client configured signature_version=UNSIGNED:
  expected: (400, 'InvalidGrantException', 'Invalid refresh token provided')
  actual:   (403, 'AccessDenied', 'Sign the request with the emulator credentials')
  (the identically shaped SIGNED call answered the expected 400 InvalidGrantException, so the divergence is the unsigned path only; the absent-refreshToken case expects (400, 'InvalidRequestException', 'Refresh token is required'))

## Steps to Reproduce
Cause 1:
1. RegisterClient(clientName=<any>, clientType='public') against the emulator's sso-oidc endpoint.
2. Build body {clientId, clientSecret, grantType:'urn:ietf:params:oauth:grant-type:device_code', deviceCode:<never issued>} and POST it to /token unsigned -> observe 400 InvalidGrantException invalid_grant (correct).
3. SigV4-sign the same POST with signing name 'sso-oauth', then overwrite the Authorization header's trailing Signature= value with 64 '0' characters and POST again.
4. Observe 400 InvalidGrantException instead of 403 InvalidSignatureException.

Cause 2:
1. POST /token?aws_iam=t with body {clientId:'arn:aws:sso::<account>:application/ssoins-<id>/apl-<id>', grantType:'refresh_token', refreshToken:<never issued>} SigV4-signed with signing name 'sso-oauth' -> observe 400 invalid_grant (correct).
2. Sign the identical request with the same valid credentials but signing name 'sso' and POST it again.
3. Observe 400 {'__type':'SerializationException','message':'missing required header `x-amz-target`'} with no x-amzn-ErrorType, instead of 403 InvalidSignatureException with the credential-scope message.

Cause 3:
1. Create two sso-oidc clients: a default (signed) one and one with botocore Config(signature_version=UNSIGNED).
2. Call create_token_with_iam(clientId='arn:aws:sso::<account>:application/ssoins-<id>/apl-<id>', grantType='refresh_token', refreshToken=<never issued>) on the signed client -> 400 InvalidGrantException 'Invalid refresh token provided' (correct).
3. Call the same operation on the UNSIGNED client.
4. Observe 403 AccessDenied 'Sign the request with the emulator credentials' instead of the same 400 InvalidGrantException. Repeat with refreshToken omitted: expected 400 InvalidRequestException 'Refresh token is required'.
