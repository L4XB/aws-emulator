Issue-Source: trace-sweep-divergence
Issue-Trace: assume-role-mfa-serial-number-character-pattern
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: assume-role-mfa-serial-number-character-pattern sts-assume-role-with-saml-minimum-session-token-size-range sts-web-identity-token-scope-length-bounds
Issue-Shape-Id: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Key: sts|AssumeRole|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: sts|AssumeRole|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sts|AssumeRole|4xx->4xx|status
Issue-Key: sts|AssumeRoleWithSAML|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: sts|AssumeRoleWithSAML|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sts|GetWebIdentityToken|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: sts|GetWebIdentityToken|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: sts|GetWebIdentityToken|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: 0ece54d3e87d72039f4de954348b749dcbba134d

# sts refuses on authorization or feature state before validating input syntax

> _Note: this issue was identified against the code base at commit `0ece54d3e87d72039f4de954348b749dcbba134d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AssumeRole

## Description
Three net-new causes in the sts emulator share one root fault: a request that is syntactically invalid is run through authorization, MFA or feature-availability checks FIRST, so the client is told it is not allowed to do something instead of being told its request is malformed. AWS evaluates request shape/constraint validation ahead of those checks and answers an HTTP 400 ValidationError (or the modelled syntax error) regardless of whether the caller would otherwise be permitted. Each cause is an independent refusal-ordering gap in a different handler; all three must be closed.

Cause 1 of 3: AssumeRole with a SerialNumber that violates its character pattern.
AWS: Smithy (com-amazonaws-sts-awssecuritytokenservicev20110615) AssumeRole.SerialNumber targets serialNumberType with @length min 9 max 256 and @pattern ^[\w+=/:,.@-]*$. A value containing a character outside that class is a constraint violation, so AWS answers HTTP 400 with Error.Code 'ValidationError' and the standard single-violation sentence. Fixed text: "1 validation error detected: Value '<value>' at 'serialNumber' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w+=/:,.@-]*"; the variable parts are the rejected value echoed from the request and the member name, while the count, the member path and the quoted pattern are fixed for this error class. The MFA code is never evaluated, because the serial number never got far enough to name a device.
Emulator: answers HTTP 403 with Error.Code 'AccessDenied' and the message 'MultiFactorAuthentication failed, unable to validate MFA code.  Please verify your MFA serial number is valid and associated with this user.' — it resolves/validates the MFA device before checking the member's pattern.
Why: a client that sends a mistyped serial number is told its MFA code failed and that it lacks permission. It retries with a fresh token code forever instead of fixing the malformed parameter, and SDK retry/error classification sees a 403 auth failure rather than a non-retryable 400 input error.
Fix: AssumeRole's input validation — the SerialNumber constraint check must run in the handler's validation phase, before MFA-device resolution and before the authorization decision.
Traces: assume-role-mfa-serial-number-character-pattern#task#6.

Cause 2 of 3: AssumeRoleWithSAML with a malformed session Policy is refused for the SAML provider instead of for the policy.
AWS: Smithy AssumeRoleWithSAML models both MalformedPolicyDocumentException (awsQueryError code 'MalformedPolicyDocument', HTTP 400) and InvalidIdentityTokenException (code 'InvalidIdentityToken', HTTP 400); Policy targets sessionPolicyDocumentType (@length 1..2048, @pattern ^[\u0009\u000A\u000D\u0020-\u00FF]+$). The recording shows AWS parsing the inline session policy first and refusing with Error.Code 'MalformedPolicyDocument' and the message 'Syntax error at position (-1,-1)' — fixed text 'Syntax error at position (' + the parser's line/column pair + ')', where (-1,-1) is what the parser reports for a document it cannot locate a position in.
Emulator: answers HTTP 400 with Error.Code 'InvalidIdentityToken' and "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; Status Code: 400; Error Code: AuthSamlManifestNotFoundException; Request ID: <uuid>; Proxy: null)" — it resolves the SAML provider before parsing the policy document, so the policy fault is never reported.
Why: a client with a bad inline session policy is told its identity provider is missing. Error.Code drives client branching (re-register the IdP vs fix the policy), so the caller remediates the wrong thing; the policy defect stays latent until the provider is created.
Fix: AssumeRoleWithSAML's handler/validation ordering — parse and validate Policy/PolicyArns before resolving the SAML provider identified by PrincipalArn.
Traces: sts-assume-role-with-saml-minimum-session-token-size-range#task#2 (same cluster: #task#4).

Cause 3 of 3: GetWebIdentityToken with Scope set under a non-OriginIdentity SubjectMode is refused as a disabled feature.
AWS: Smithy GetWebIdentityToken.Scope targets webIdentityTokenScopeType (@length 1..256, pattern ^[\x21\x23-\x2B\x2D-\x5B\x5D-\x7E]+( ...)*$) and SubjectMode targets the webIdentityTokenSubjectModeType enum; OutboundWebIdentityFederationDisabledException is modelled at HTTP 403. The recording shows the request-combination rule enforced first: HTTP 400, Error.Code 'ValidationError', message 'Scope can be specified only when SubjectMode is OriginIdentity.' — that sentence is fixed text for this error class (member names Scope/SubjectMode and the permitted mode are the rule, not per-run values).
Emulator: answers HTTP 403 with Error.Code 'OutboundWebIdentityFederationDisabledException' and 'OutboundWebIdentityFederation is disabled.' — the account/feature gate is consulted before the Scope/SubjectMode combination is validated.
Why: the caller cannot distinguish 'this API is turned off for my account' from 'this parameter combination is illegal'. Enabling outbound web-identity federation will not make the call succeed, and the 403 is classified as an authorization problem rather than a request defect.
Fix: GetWebIdentityToken's input validation — enforce the Scope-requires-SubjectMode=OriginIdentity rule in the validation phase, ahead of the outbound-federation feature check.
Traces: sts-web-identity-token-scope-length-bounds#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (76 fixtures, 300 steps, 242 passed):

Cause 1 — assume-role-mfa-serial-number-character-pattern#task#6 (AssumeRole):
  status: expected 400, got 403
  $.ErrorResponse.Error.Code: expected 'ValidationError', got 'AccessDenied'
  $.ErrorResponse.Error.Message: expected "1 validation error detected: Value 'Tokén_9key' at 'serialNumber' failed to satisfy constraint: Member must satisfy regular expression pattern: [\w+=/:,.@-]*", got 'MultiFactorAuthentication failed, unable to validate MFA code.  Please verify your MFA serial number is valid and associated with this user.'

Cause 2 — sts-assume-role-with-saml-minimum-session-token-size-range#task#2 (AssumeRoleWithSAML), also #task#4:
  status 400 on both sides
  $.ErrorResponse.Error.Code: expected 'MalformedPolicyDocument', got 'InvalidIdentityToken'
  $.ErrorResponse.Error.Message: expected 'Syntax error at position (-1,-1)', got "Specified provider doesn't exist (Service: AWSOpenIdDiscoveryService; Status Code: 400; Error Code: AuthSamlManifestNotFoundException; Request ID: <uuid>; Proxy: null)"

Cause 3 — sts-web-identity-token-scope-length-bounds#task#3 (GetWebIdentityToken):
  status: expected 400, got 403
  $.ErrorResponse.Error.Code: expected 'ValidationError', got 'OutboundWebIdentityFederationDisabledException'
  $.ErrorResponse.Error.Message: expected 'Scope can be specified only when SubjectMode is OriginIdentity.', got 'OutboundWebIdentityFederation is disabled.'

Model grounding: smithy_query on services/service-com-amazonaws-sts-awssecuritytokenservicev20110615/smithy-model/com-amazonaws-sts-awssecuritytokenservicev20110615.json — AssumeRole.SerialNumber @length 9..256 @pattern ^[\w+=/:,.@-]*$; AssumeRoleWithSAML errors MalformedPolicyDocumentException(400,'MalformedPolicyDocument') and InvalidIdentityTokenException(400,'InvalidIdentityToken'); GetWebIdentityToken.Scope/SubjectMode and OutboundWebIdentityFederationDisabledException(403).

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from this checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Cause 1: replay fixture assume-role-mfa-serial-number-character-pattern, step task#6 — AssumeRole with a SerialNumber containing a character outside [\w+=/:,.@-] (e.g. an accented letter) plus a TokenCode. Expect 400 ValidationError naming 'serialNumber' and the pattern; observe 403 AccessDenied about MFA.
4. Cause 2: replay fixture sts-assume-role-with-saml-minimum-session-token-size-range, step task#2 — AssumeRoleWithSAML with an unparseable inline Policy. Expect 400 MalformedPolicyDocument 'Syntax error at position (-1,-1)'; observe 400 InvalidIdentityToken "Specified provider doesn't exist ...".
5. Cause 3: replay fixture sts-web-identity-token-scope-length-bounds, step task#3 — GetWebIdentityToken with Scope set and SubjectMode not OriginIdentity. Expect 400 ValidationError 'Scope can be specified only when SubjectMode is OriginIdentity.'; observe 403 OutboundWebIdentityFederationDisabledException.
