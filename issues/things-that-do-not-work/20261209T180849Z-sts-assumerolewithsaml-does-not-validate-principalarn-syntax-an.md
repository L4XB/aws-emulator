Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sts.assume-role-with-saml-principal-arn-control-character-rejected
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts.assume-role-with-saml-principal-arn-control-character-rejected|run#6|AssertionError|assert (code, message) == ("ValidationError", "Principal ARN is invalid"), (
Issue-Commit: 1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943

# sts AssumeRoleWithSAML does not validate PrincipalArn syntax: an ARN holding a control character is refused as a missing provider (InvalidIdentityToken) instead of ValidationError "Principal ARN is invalid"

> _Note: this issue was identified against the code base at commit `1d4f9ba57ecbfc5d286555d4e9b8f1a1bad89943`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRoleWithSAML

## Description
One net-new root cause.

Cause 1 of 1: AssumeRoleWithSAML skips syntactic validation of the PrincipalArn parameter and goes straight to SAML-provider resolution, so a PrincipalArn that is not a legal ARN string is reported as a provider-not-found condition rather than as a request-validation failure.

AWS: Smithy: AssumeRoleWithSAML.PrincipalArn is required and targets com.amazonaws.sts#arnType, which carries @length(min:20, max:2048) and @pattern "^[\\u0009\\u000A\\u000D\\u0020-\\u007E\\u0085\\u00A0-\\uD7FF\\uE000-\\uFFFD\\u10000-\\u10FFFF]+$". The DEL control character U+007F is outside every allowed range in that pattern (the printable run stops at \u007E), so an ARN ending in DEL is not an arnType value. Recorded behavior: AWS rejects such a PrincipalArn during input validation, before any provider lookup, with HTTP 400, error code "ValidationError" and Error.Message exactly "Principal ARN is invalid" — that message is wholly fixed text for this error class, with no request- or state-derived parts. The legal neighbour (the same ARN with the control character removed) passes validation and only then fails provider resolution, with code "InvalidIdentityToken" and a message whose fixed text is "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; Status Code: 400; Error Code: AuthSamlManifestNotFoundException; Request ID: " + <the request's own id> + "; Proxy: null)" — only the request id there is a per-call value.

Emulator: both ARNs take the provider-resolution path. For the control-character ARN the emulator answers the InvalidIdentityToken refusal — "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; Status Code: 400; Error Code: AuthSamlManifestNotFoundException; Request ID: <uuid>; Proxy: null)" — i.e. the refusal reserved for a well-formed ARN naming a provider that does not exist. No ValidationError is ever produced, so the two distinct request classes (malformed ARN vs. absent provider) are indistinguishable to the caller.

Why: a client cannot tell a client-side formatting bug from a missing/mis-provisioned IdP. ValidationError is a permanent request defect a caller must fix in code; InvalidIdentityToken is an identity/trust condition that federation clients and SDK retry/error-classification layers treat as a token or provider problem and commonly surface to the end user as "re-authenticate" or retry against the IdP. Validation suites that assert the malformed-input class, and any logic branching on Error.Code, take the wrong branch.

Fix: AssumeRoleWithSAML's input validation in the STS handler — enforce the arnType @pattern (and @length) on PrincipalArn (and, for the same reason, RoleArn) and emit the 400 ValidationError "Principal ARN is invalid" refusal from the validation stage, ahead of the SAML-provider lookup that produces InvalidIdentityToken.

Traces: sts.assume-role-with-saml-principal-arn-control-character-rejected (the check also confirms the legal-neighbour InvalidIdentityToken path, which the emulator serves correctly).

## Evidence
Check: sts.assume-role-with-saml-principal-arn-control-character-rejected [mismatch]

Request: AssumeRoleWithSAML with RoleArn=arn:aws:iam::<account>:role/<generated-role-name>, PrincipalArn=arn:aws:iam::<account>:saml-provider/<generated-idp-name> + U+007F (DEL), SAMLAssertion="PHNhbWxwOlJlc3BvbnNlIC8+" (an unsigned, attribute-less SAML Response).

Expected (AWS): HTTP 400, Error.Code = "ValidationError", Error.Message = "Principal ARN is invalid".

Actual (emulator): HTTP 400, Error.Code = "InvalidIdentityToken", Error.Message = "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; Status Code: 400; Error Code: AuthSamlManifestNotFoundException; Request ID: eec6bc38-9a7a-4772-8a8b-5caadca7c4cb; Proxy: null)" — the request id is a per-run value and is not itself the divergence; the divergence is the error code and the message's fixed text.

Assertion raised:
  assert (code, message) == ("ValidationError", "Principal ARN is invalid")
  AssertionError: a provider ARN ending in DEL was refused with 'InvalidIdentityToken': "Specified provider doesn't exist (...)"

Model basis: com.amazonaws.sts#arnType @pattern excludes U+007F (allowed printable run is \u0020-\u007E), and AssumeRoleWithSAMLRequest.PrincipalArn targets arnType with @required.

## Steps to Reproduce
1. Pick an account id and build a syntactically valid SAML provider ARN: arn:aws:iam::<account>:saml-provider/<name>.
2. Call sts:AssumeRoleWithSAML with RoleArn=arn:aws:iam::<account>:role/<any-name>, SAMLAssertion="PHNhbWxwOlJlc3BvbnNlIC8+", and PrincipalArn = that ARN with a single U+007F (DEL) appended.
3. Observe the refusal: the emulator answers Error.Code "InvalidIdentityToken" with the "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; ... AuthSamlManifestNotFoundException; ...)" message; AWS answers HTTP 400 Error.Code "ValidationError" with Error.Message "Principal ARN is invalid".
4. Repeat the call with the DEL character removed. Both AWS and the emulator refuse with InvalidIdentityToken and the relayed "Specified provider doesn't exist (...)" envelope — confirming the emulator never distinguishes the malformed-ARN class from the missing-provider class.
