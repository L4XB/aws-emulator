Issue-Source: trace-sweep-divergence
Issue-Trace: cognito-identity-developer-authenticated-identity-flow
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cognito-identity-developer-authenticated-identity-flow
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity|GetOpenIdTokenForDeveloperIdentity|2xx->2xx|$.Token
Issue-Commit: 0f1fc9bc883beb03e0a7ebb57f30326f88db895b

# cognito-identity: the OpenID token minted for a developer identity is not signed with the RS512 key its header advertises

> _Note: this issue was identified against the code base at commit `0f1fc9bc883beb03e0a7ebb57f30326f88db895b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetOpenIdTokenForDeveloperIdentity

## Description
One cause.

Cause 1 of 1: GetOpenIdTokenForDeveloperIdentity returns 200 with a Token whose JWS signature segment is not an RS512 signature, even though the token's own JOSE header declares alg=RS512 and names a key id (kid).

AWS: Smithy: GetOpenIdTokenForDeveloperIdentity output member Token targets OIDCToken (sensitive), documented as "An OpenID token." The model does not describe the token's internal encoding, so for the signature itself this is recorded behavior only. The recording shows AWS returning a three-segment compact JWS whose header is {"alg":"RS512","kid":"<region>-<key-id>","typ":"JWS"} and whose payload carries iss=https://cognito-identity.amazonaws.com, aud=<identity pool id>, sub=<identity id>, amr=["authenticated","cognito-identity.amazonaws.com",<developer provider name>,<developer provider name>:<pool id>:<developer user identifier>], iat, exp and jti. Because the declared alg is RS512 (RSASSA-PKCS1-v1_5 with SHA-512), the signature segment is the raw RSA signature over "<header>.<payload>" under the RSA key named by kid, so its length is the key's modulus length: in the recording the segment is 342 base64url characters, i.e. 256 bytes, a 2048-bit RSA signature. Any relying party (and Cognito's own GetCredentialsForIdentity / STS AssumeRoleWithWebIdentity consumption of the token) verifies that signature against the public key for kid before trusting the claims. Status 200 and no error code are involved on either side.

Emulator: the emulator answers 200 and emits a token whose header and payload are byte-identical to AWS's for the same request (same alg, same kid, same iss/aud/sub/amr/iat/exp; only jti differs, which is a per-run unique id and is NOT the complaint here), but whose third segment is only 215 base64url characters -- 161 bytes. 161 bytes is not an RSA modulus length at all, so the value cannot be an RSASSA-PKCS1-v1_5 signature under any RSA key, let alone the 2048-bit key the kid in the very same header announces. Hypothesis: the token minter concatenates an opaque/random or non-RSA (e.g. HMAC-derived or truncated) blob as the signature instead of signing header.payload with the RSA private key whose public half the emulator publishes for that kid.

Why: a client that does what AWS clients legitimately do with this token -- verify the JWS against the advertised kid's public key before accepting the identity, or hand the token to GetCredentialsForIdentity / AssumeRoleWithWebIdentity for a real signature check -- rejects every token the emulator mints. The claims are right, so the failure looks like a key-rollover or tampering problem rather than an emulator gap, and developer-authenticated identity flows (the whole point of this operation) cannot be exercised end to end. Any JWT library will fail with a bad-signature error on a 161-byte RS512 signature.

Fix: the OIDC token minting/signing component behind the cognito-identity GetOpenIdTokenForDeveloperIdentity handler (shared with GetOpenIdToken, which mints the same token shape). It must sign the "<header>.<payload>" input with the RSA private key corresponding to the kid it stamps into the header, using RSASSA-PKCS1-v1_5 + SHA-512, and base64url-encode the full modulus-length signature -- 256 bytes / 342 base64url characters for a 2048-bit key -- rather than emitting a fixed-length opaque blob. The key published for that kid must be the key actually used, so the same material has to be reachable from whatever serves the emulator's public JWKS and from the token verification path used by GetCredentialsForIdentity.

Traces: fixture cognito-identity-developer-authenticated-identity-flow, steps task#3 and task#7 (both GetOpenIdTokenForDeveloperIdentity, same cause). Detail reported by replay: "$.Token: value_mismatch", expected status 200, actual status 200.

Related but not covering this: the open issues 20261125T014344Z-cognito-identity-getcredentialsforidentity-vends-a-credentials-accesskeyid-that.md and 20261029T230931Z-cognito-identity-identity-merge-and-login-list-state.md own the other two divergences in this fixture family (GetCredentialsForIdentity AccessKeyId class, and DescribeIdentity Logins state); neither mentions the OpenID token signature.

## Evidence
Fixture cognito-identity-developer-authenticated-identity-flow, step task#3 (also task#7), operation GetOpenIdTokenForDeveloperIdentity.

Expected (recorded AWS, status 200): $.Token = a compact JWS with
  header  {"alg":"RS512","kid":"<region>-<key id>","typ":"JWS"}
  payload {"iss":"https://cognito-identity.amazonaws.com","aud":"<identity pool id>","sub":"<identity id>","amr":["authenticated","cognito-identity.amazonaws.com","<developer provider name>","<developer provider name>:<pool id>:<developer user id>"],"iat":<epoch>,"exp":<epoch>,"jti":"<uuid>"}
  signature = 342 base64url chars = 256 bytes (2048-bit RSASSA-PKCS1-v1_5/SHA-512 signature over "<header>.<payload>")

Actual (emulator, status 200): identical header; identical payload except the per-run jti; signature = 215 base64url chars = 161 bytes.

161 bytes is not a valid RSA signature length for any RSA key, so the emitted segment cannot verify as RS512 under the kid the token's own header names. The status (200) and the absence of an error code match; the divergence is confined to the signature segment. Note explicitly: the differing jti (a per-run uuid) and the differing signature bytes-for-the-same-key are NOT the claim -- the claim is that the signature segment has a length no RS512 signature can have, which is run-independent.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay the wire corpus (trace set simparity-wire-aws-v1); fixture cognito-identity-developer-authenticated-identity-flow, step task#3.
3. In that flow: create an identity pool allowing the developer provider, then call GetOpenIdTokenForDeveloperIdentity with IdentityPoolId=<pool>, Logins={"<developer provider name>": "<developer user identifier>"}.
4. Split the returned Token on '.' into three segments. Base64url-decode segment 1 and confirm it reads {"alg":"RS512","kid":"...","typ":"JWS"}.
5. Base64url-decode segment 3 and measure its length: the emulator yields 161 bytes (215 base64url chars). AWS yields 256 bytes (342 base64url chars) for the 2048-bit key named by kid.
6. Feed the token to any JWT/JWS library with alg RS512 and the public key published for that kid: verification fails on the signature, whereas the recorded AWS token verifies.
7. Step task#7 of the same fixture repeats the call and diverges identically.
