Issue-Source: trace-sweep-divergence
Issue-Trace: sts-assume-role-policy-arn-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sts-assume-role-policy-arn-length-bounds sts-assume-role-provided-context-assertion-length sts-assume-role-provided-context-provider-arn-characters sts-assume-role-provided-contexts-count-bounds sts-assume-role-session-tag-count-bounds sts-assume-role-transitive-tag-key-length-bounds sts-assume-role-transitive-tag-key-pattern sts-assume-role-provided-context-provider-arn-length-bounds sts-assume-role-token-code-fixed-length sts-assume-role-with-saml-assertion-length-bounds sts-assume-role-with-saml-policy-character-range sts-assume-role-with-saml-principal-arn-length-bounds sts-assume-role-with-saml-role-arn-length-bounds sts-assume-role-with-web-identity-provider-id-length-bounds
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|AssumeRole|4xx->2xx|$.ErrorResponse
Issue-Key: sts|AssumeRole|4xx->2xx|status
Issue-Key: sts|AssumeRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sts|AssumeRole|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: sts|AssumeRoleWithSAML|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: sts|AssumeRoleWithSAML|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sts|AssumeRoleWithWebIdentity|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: sts|AssumeRoleWithWebIdentity|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sts|AssumeRoleWithWebIdentity|4xx->4xx|status
Issue-Commit: 1d27b396dfbec6c00488fd294aeff77f0ac8dba7

# sts AssumeRole-family input validation: wrong error class, wrong message text, or no refusal at all (7 causes)

> _Note: this issue was identified against the code base at commit `1d27b396dfbec6c00488fd294aeff77f0ac8dba7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Seven net-new causes in the request-validation layer shared by AssumeRole, AssumeRoleWithSAML and AssumeRoleWithWebIdentity. The shared fault: the emulator does not validate each input member on its own terms — it either skips the check entirely and vends credentials, or collapses a whole family of distinct rejections onto ONE error class and ONE hand-written sentence. For an awsQuery service the status, the Error.Code and the Error.Message are all part of the wire contract, so each of these is a client-visible divergence.

Cause 1 of 7: a PolicyArns entry that is not an IAM managed-policy ARN is accepted and credentials are vended.
AWS: Smithy: sts#AssumeRole input member `PolicyArns` (policyDescriptorListType of PolicyDescriptorType, whose `arn` is arnType @length 20..2048). A syntactically well-formed ARN that is not an IAM managed-policy ARN is refused. Recorded response: HTTP 400, ErrorResponse.Error.Type `Sender`, Code `ValidationError`, Message `At least one ARN in the request is not an IAM Managed Policy ARN.` — the whole sentence is fixed text for this error class (it names no request value), and RequestId is per-run.
Emulator: HTTP 200 with a full AssumeRoleResult — no ErrorResponse element at all (`$.ErrorResponse: missing`).
Why: the request AWS refuses succeeds here, so a client is handed a session whose permission boundary was never applied as AWS would apply it. Code written against AWS never sees the ValidationError and its error path is never exercised; worse, a test that asserts a bad PolicyArns is rejected passes against AWS and fails against the emulator only by succeeding.
Fix: AssumeRole's input validation — validate every PolicyArns[].arn is an IAM managed-policy ARN before minting credentials.
Traces: sts-assume-role-policy-arn-length-bounds#task#4 (cluster also covers #task#6).

Cause 2 of 7: every ProvidedContexts rejection reuses one emulator-authored sentence instead of AWS's message for the error class.
AWS: Smithy: sts#AssumeRole input `ProvidedContexts` (ProvidedContextsListType @length 1..5, member ProvidedContext{ProviderArn: arnType @length 20..2048, ContextAssertion: contextAssertionType @length 4..3072}); error InvalidContextAssertionException -> awsQueryError Code `InvalidContextAssertion`, HTTP 400. Recorded response for an out-of-range/invalid ContextAssertion: HTTP 400, Code `InvalidContextAssertion`, Message `Invalid context assertion.` — fixed text, no request values interpolated.
Emulator: HTTP 400 and the right Code, but Message `The context assertion that was provided is invalid: it does not match a trusted context provider.` — the model's *documentation* prose, not the service's message.
Why: the message is the only part of this response that distinguishes one context failure from another; clients and humans match or log on it, and the emulator's sentence additionally asserts a cause ("does not match a trusted context provider") that is not what was wrong with the request.
Fix: AssumeRole's validation/error serializer for ProvidedContexts — emit AWS's message text for the class.
Traces: sts-assume-role-provided-context-assertion-length#task#2 (cluster of 11, incl. sts-assume-role-provided-contexts-count-bounds#task#2, sts-assume-role-session-tag-count-bounds#task#2, sts-assume-role-transitive-tag-key-pattern#task#2).

Cause 3 of 7: an invalid ProvidedContexts[].ProviderArn is reported as a context-assertion failure instead of a ValidationError about the ARN.
AWS: Smithy: ProvidedContext.ProviderArn is arnType @length 20..2048 with the printable-character @pattern. Recorded response when it is out of bounds/malformed: HTTP 400, Code `ValidationError`, Message `Invalid ProviderArn.` (fixed text).
Emulator: HTTP 400 with Code `InvalidContextAssertion` and Message `The context assertion that was provided is invalid: it does not match a trusted context provider.` — the ProviderArn member is never validated separately; the whole ProvidedContexts structure is judged by one check.
Why: the client is told the assertion is untrusted when in fact its provider ARN is malformed, so retry logic aims at the wrong input: re-minting a context assertion will never fix a bad ARN. The Code is wrong too, so error-class-based handling (ValidationError = fix the request, InvalidContextAssertion = refresh the assertion) branches the wrong way.
Fix: AssumeRole's input validation — check ProviderArn's length/pattern as its own rule and raise ValidationError.
Traces: sts-assume-role-provided-context-provider-arn-length-bounds#task#4 (cluster also covers #task#5).

Cause 4 of 7: the MFA "serial number and token code must be supplied together" refusal is worded as an MFA-code validation failure.
AWS: Smithy: sts#AssumeRole inputs `SerialNumber` (@length 9..256) and `TokenCode` (@length 6..6, @pattern ^[\d]*$) — the two are only meaningful as a pair. Recorded response when one is present without the other: HTTP 403, Message `MultiFactorAuthentication failed, must provide both MFA serial number and one time pass code.` — fixed text for this class, no request values.
Emulator: HTTP 403 with the right Code but Message `MultiFactorAuthentication failed, unable to validate MFA code.  Please verify your MFA serial number is valid and associated with this user.` — AWS's message for a DIFFERENT class (a code that failed to validate against a known serial).
Why: the two failures demand opposite actions. AWS's wording tells the caller its request was incomplete; the emulator's tells it the MFA device/code is wrong, sending a client (or an operator reading logs) to re-enroll a device when the fix is to send both parameters.
Fix: AssumeRole's MFA validation — branch on the missing-pair case before attempting code validation and emit the pair message.
Traces: sts-assume-role-token-code-fixed-length#task#4.

Cause 5 of 7: AssumeRoleWithSAML's member validation collapses onto InvalidIdentityToken with a fabricated downstream-service sentence.
AWS: Smithy: sts#AssumeRoleWithSAML inputs `PrincipalArn` and `RoleArn` (arnType, required, @length 20..2048), `SAMLAssertion` (@length 4..100000), `Policy` (@length 1..2048, @pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$); modeled error InvalidIdentityTokenException -> Code `InvalidIdentityToken`, HTTP 400. Recorded response for a malformed PrincipalArn: HTTP 400, Code `ValidationError`, Message `Principal ARN is invalid` (fixed text; no values interpolated, no trailing period).
Emulator: HTTP 400 with Code `InvalidIdentityToken` and Message "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; Status Code: 400; Error Code: AuthSamlManifestNotFoundException; Request ID: <uuid>; Proxy: null)" — one canned nested-exception sentence served for every malformed input on this operation, carrying a per-run request id and a service/error-code pair AWS does not return here.
Why: input-shape violations are indistinguishable from identity-provider problems, so a client cannot tell a request it must fix from a federation it must re-establish; the Code it branches on is wrong for every one of these.
Fix: AssumeRoleWithSAML's input validation — validate each member against its modeled constraints and raise ValidationError with the per-member message, reserving InvalidIdentityToken for actual assertion/provider failures.
Traces: sts-assume-role-with-saml-assertion-length-bounds#task#2 (cluster of 6, incl. sts-assume-role-with-saml-policy-character-range#task#1, sts-assume-role-with-saml-principal-arn-length-bounds#task#2, sts-assume-role-with-saml-role-arn-length-bounds#task#4).

Cause 6 of 7: the AssumeRoleWithSAML RoleArn ValidationError message is emulator-authored and echoes the submitted ARN.
AWS: Smithy: sts#AssumeRoleWithSAML `RoleArn` (arnType, required, @length 20..2048). Recorded response for a malformed RoleArn: HTTP 400, Code `ValidationError`, Message `Request ARN is invalid` — the entire message is fixed text; AWS does NOT quote the offending ARN back.
Emulator: HTTP 400 with the right Code but Message "RoleArn '<the submitted arn>' is not an IAM role ARN of the form arn:<partition>:iam::<account>:role/<name>" — a different sentence that interpolates the request value.
Why: the message is part of the response contract; a client asserting on, or logging, AWS's text sees neither the expected wording nor a stable string (the emulator's varies with the submitted ARN).
Fix: AssumeRoleWithSAML's validation/error serializer — emit the fixed `Request ARN is invalid` text for a malformed RoleArn.
Traces: sts-assume-role-with-saml-role-arn-length-bounds#task#2.

Cause 7 of 7: AssumeRoleWithWebIdentity answers the ProviderId-with-an-OIDC-token case with 400 InvalidIdentityToken instead of 403 AccessDenied.
AWS: Smithy: sts#AssumeRoleWithWebIdentity inputs `WebIdentityToken` (required, @length 4..20000) and `ProviderId` (urlType @length 4..2048); modeled errors include InvalidIdentityTokenException (Code `InvalidIdentityToken`, HTTP 400). Recorded response when a ProviderId accompanies an OpenID Connect ID token: HTTP 403, Code `AccessDenied`, Message `Unrecognized OAuth provider. Do not include a provider parameter when submitting OpenIDConnect ID tokens` — fixed text for the class (AccessDenied here is a service-level error, not one of the operation's modeled shapes: recorded behavior).
Emulator: HTTP 400, Code `InvalidIdentityToken`, Message `The ID Token provided is not a valid JWT. (You may see this error if you sent an Access Token)` — it judges the token instead of the illegal parameter combination.
Why: status class, error code and message are all wrong, so a client's retry/alarm policy misclassifies the failure: 400 InvalidIdentityToken reads as "fetch a fresh token and retry" (the retry can never succeed, because the ProviderId must be dropped), where AWS's 403 AccessDenied reads as a request the caller must change.
Fix: AssumeRoleWithWebIdentity's input validation — reject ProviderId presented with an OIDC ID token as 403 AccessDenied with AWS's message, ahead of token parsing.
Traces: sts-assume-role-with-web-identity-provider-id-length-bounds#task#3 (cluster also covers #task#5).

Relation to open issues: the open sts issues 20261029T191504Z-sts-vended-credentials-and-policy-size-members-diverge and 20261127T102610Z-sts-a-correctly-signed-query-request-that-carries own other replay keys in this corpus (credential-value and request-signing divergences); neither covers any of the seven validation causes above.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (59 fixtures, 218 steps, 166 passed, 52 mismatched). Expected values are the recorded AWS responses; actual are the emulator's.

Cause 1 — sts-assume-role-policy-arn-length-bounds#task#4: `status: expected 400, got 200` and `$.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': 'At least one ARN in the request is not an IAM Managed Policy ARN.'}, 'RequestId': '<shaped-not-asserted>'}, got None)`. 2 steps affected.

Cause 2 — sts-assume-role-provided-context-assertion-length#task#2: `$.ErrorResponse.Error.Message: value_mismatch (expected 'Invalid context assertion.', got 'The context assertion that was provided is invalid: it does not match a trusted context provider.')`. Status 400 and Code matched. 11 steps affected.

Cause 3 — sts-assume-role-provided-context-provider-arn-length-bounds#task#4: `$.ErrorResponse.Error.Code: value_mismatch (expected 'ValidationError', got 'InvalidContextAssertion')` and `$.ErrorResponse.Error.Message: value_mismatch (expected 'Invalid ProviderArn.', got 'The context assertion that was provided is invalid: it does not match a trusted context provider.')`. 2 steps affected.

Cause 4 — sts-assume-role-token-code-fixed-length#task#4: `$.ErrorResponse.Error.Message: value_mismatch (expected 'MultiFactorAuthentication failed, must provide both MFA serial number and one time pass code.', got 'MultiFactorAuthentication failed, unable to validate MFA code.  Please verify your MFA serial number is valid and associated with this user.')`. Status 403 matched.

Cause 5 — sts-assume-role-with-saml-assertion-length-bounds#task#2: `$.ErrorResponse.Error.Code: value_mismatch (expected 'ValidationError', got 'InvalidIdentityToken')` and `$.ErrorResponse.Error.Message: value_mismatch (expected 'Principal ARN is invalid', got "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; Status Code: 400; Error Code: AuthSamlManifestNotFoundException; Request ID: 9ccb1f62-728b-4fed-9429-f85085ad98e8; Proxy: null)")`. The request id in that message is per-run and is not itself the defect; the Code and the sentence are. 6 steps affected.

Cause 6 — sts-assume-role-with-saml-role-arn-length-bounds#task#2: `$.ErrorResponse.Error.Message: value_mismatch (expected 'Request ARN is invalid', got "RoleArn 'arn:aws:iam::aws:rol' is not an IAM role ARN of the form arn:<partition>:iam::<account>:role/<name>")`. The quoted ARN is this fixture's request value; the defect is that AWS's message interpolates nothing here.

Cause 7 — sts-assume-role-with-web-identity-provider-id-length-bounds#task#3: `status: expected 403, got 400`, `$.ErrorResponse.Error.Code: value_mismatch (expected 'AccessDenied', got 'InvalidIdentityToken')`, `$.ErrorResponse.Error.Message: value_mismatch (expected 'Unrecognized OAuth provider. Do not include a provider parameter when submitting OpenIDConnect ID tokens', got 'The ID Token provided is not a valid JWT. (You may see this error if you sent an Access Token)')`. 2 steps affected.

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus against the emulator, or drive the awsQuery endpoint directly with sigv4-signed POSTs to the sts endpoint (Version=2011-06-15):

Cause 1: AssumeRole with a valid RoleArn/RoleSessionName and PolicyArns.member.1.arn set to a well-formed ARN that is not an IAM managed-policy ARN (e.g. a 20-character arn at the @length floor). Expect 400 ValidationError 'At least one ARN in the request is not an IAM Managed Policy ARN.'; observe 200 with AssumeRoleResult. (fixture sts-assume-role-policy-arn-length-bounds, task#4 and task#6)
Cause 2: AssumeRole with ProvidedContexts.member.1.ContextAssertion outside @length 4..3072 (or otherwise invalid). Expect 400 InvalidContextAssertion 'Invalid context assertion.'; observe the emulator's 'does not match a trusted context provider' sentence. (sts-assume-role-provided-context-assertion-length, task#2)
Cause 3: AssumeRole with ProvidedContexts.member.1.ProviderArn outside @length 20..2048. Expect 400 ValidationError 'Invalid ProviderArn.'; observe 400 InvalidContextAssertion with the context-assertion sentence. (sts-assume-role-provided-context-provider-arn-length-bounds, task#4/#5)
Cause 4: AssumeRole with TokenCode supplied and SerialNumber omitted (or vice versa). Expect 403 '...must provide both MFA serial number and one time pass code.'; observe the 'unable to validate MFA code' sentence. (sts-assume-role-token-code-fixed-length, task#4)
Cause 5: AssumeRoleWithSAML with a malformed PrincipalArn (and a valid RoleArn/SAMLAssertion). Expect 400 ValidationError 'Principal ARN is invalid'; observe 400 InvalidIdentityToken with the AWSOpenIdDiscoveryService sentence. (sts-assume-role-with-saml-assertion-length-bounds, task#2)
Cause 6: AssumeRoleWithSAML with a RoleArn that is not an IAM role ARN. Expect 400 ValidationError 'Request ARN is invalid'; observe the emulator's 'RoleArn ... is not an IAM role ARN of the form ...' sentence. (sts-assume-role-with-saml-role-arn-length-bounds, task#2)
Cause 7: AssumeRoleWithWebIdentity with an OIDC ID token in WebIdentityToken AND a ProviderId parameter. Expect 403 AccessDenied 'Unrecognized OAuth provider. Do not include a provider parameter when submitting OpenIDConnect ID tokens'; observe 400 InvalidIdentityToken 'The ID Token provided is not a valid JWT...'. (sts-assume-role-with-web-identity-provider-id-length-bounds, task#3/#5)
