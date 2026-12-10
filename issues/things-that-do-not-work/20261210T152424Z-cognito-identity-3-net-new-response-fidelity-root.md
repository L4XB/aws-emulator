Issue-Source: trace-sweep-divergence
Issue-Trace: cogid-credentials-logins-map-entry-bound
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cogid-credentials-logins-map-entry-bound cognito-identity-credentials-custom-role-arn-length-bounds cognito-identity-credentials-for-identity-login-key-length-bound cognito-identity-credentials-login-token-length-bounds cogid-lookup-developer-identity-user-identifier-length-bounds cogid-lookup-next-token-length-limit cogid-merge-source-user-identifier-length-limit cognito-identity-merge-destination-identifier-length-bound cogid-delete-identities-member-id-length-bound cogid-describe-identity-id-length-bound cognito-identity-describe-identity-id-hex-case-cell delete-identities-duplicate-ids-invalid-parameter cogid-create-identity-pool-tag-key-length-bound cognito-identity-delete-identity-pool-id-pattern-cells cognito-identity-identity-pool-developer-provider-name-length-bound cognito-identity-identity-pool-login-provider-count-bound cognito-identity-identity-pool-name-length-bounds cognito-identity-update-identity-pool-id-pattern-edge cognito-identity-update-pool-name-pattern-cell
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity|LookupDeveloperIdentity|4xx->4xx|$.message
Issue-Key: cognito-identity|MergeDeveloperIdentities|4xx->4xx|$.message
Issue-Key: cognito-identity|DescribeIdentity|2xx->2xx|$.CreationDate
Issue-Key: cognito-identity|DescribeIdentity|2xx->2xx|$.LastModifiedDate
Issue-Key: cognito-identity|DescribeIdentityPool|2xx->2xx|$.CreationDate
Issue-Key: cognito-identity|DescribeIdentityPool|2xx->2xx|$.LastModifiedDate
Issue-Related: 20261210T152424Z-cognito-identity-6-net-new-root-causes-modeled.md
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: b72c096d242403404f629a337d72c70afaf66c37

# cognito-identity: 3 net-new response-fidelity root causes - wrong refusal message for unmatched logins, validation messages truncate the offending value, DateType timestamps carry sub-millisecond precision

> _Note: this issue was identified against the code base at commit `b72c096d242403404f629a337d72c70afaf66c37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCredentialsForIdentity

## Description
This issue bundles THREE distinct net-new root causes where the cognito-identity emulator returns the right HTTP status and (except in cause 1's message) the right error code, but the response PAYLOAD does not match what AWS serves. All three must be fixed and re-replayed before closing.

=== Cause 1 of 3: GetCredentialsForIdentity refuses logins that do not match the identity with the invalid-Cognito-token message instead of the logins-mismatch message ===
AWS: Smithy (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice): GetCredentialsForIdentity.Logins targets LoginsMap (@length 0..10, key IdentityProviderName @length 1..128, value IdentityProviderToken @length 1..50000, sensitive) and the operation models NotAuthorizedException. Recorded behavior: when the supplied Logins map contains no login valid for the named identity or its pool - a provider key the identity has no login for, or a token value that is not a login of this identity - the refusal carries HTTP 400 and the message fixed text 'Logins don't match. Please include at least one valid login for this identity or identity pool.' The message has NO variable parts; it is the fixed text of this refusal class. AWS reserves the DIFFERENT fixed text 'Invalid login token. Not a Cognito token.' for the narrower class where a token presented under the reserved key cognito-identity.amazonaws.com was not minted by this pool.
Emulator: for the logins-mismatch class the emulator answers HTTP 400 with the right error code but the message 'Invalid login token. Not a Cognito token.' - it serves the invalid-Cognito-token text for every unmatched-login refusal, including requests whose Logins carry an ordinary (non-reserved) provider key. The two message classes are collapsed onto the narrower one.
Why: the two refusals have different remediations - 'supply a login this identity actually has' vs 're-authenticate against the pool that minted the token' - and clients, retry logic and operators reading logs key on the message text, so they take the wrong branch and report a misleading cause to the end user.
Note: this is the MIRROR of cause 1 of the open issue 20261102T112202Z-cognito-identity-3-net-new-behavioral-root-causes.md, which reports the foreign-pool token being refused with the logins-mismatch text. That issue does not cover this direction (the generic unmatched-login refusal now carrying the invalid-token text) and does not carry these fixture steps; the selection between the two message classes must be fixed in BOTH directions.
Fix: the login-verification error-message selection in the GetCredentialsForIdentity handler - select 'Invalid login token. Not a Cognito token.' only for a token presented under the reserved cognito-identity.amazonaws.com key that this pool did not mint, and 'Logins don't match. Please include at least one valid login for this identity or identity pool.' for every other unmatched-login refusal.
Traces: cogid-credentials-logins-map-entry-bound#task#3 (cluster of 7 steps, incl. cognito-identity-credentials-custom-role-arn-length-bounds#task#6, cognito-identity-credentials-for-identity-login-key-length-bound#task#3..5, cognito-identity-credentials-login-token-length-bounds#task#4..5).

=== Cause 2 of 3: the validation envelope truncates the offending value and substitutes a byte-count marker ===
AWS: Smithy: LookupDeveloperIdentity.DeveloperUserIdentifier and MergeDeveloperIdentities.SourceUserIdentifier / DestinationUserIdentifier all target DeveloperUserIdentifier with @length {min: 1, max: 1024}. An over-length value is refused with HTTP 400 ValidationException and the standard framework envelope:
  1 validation error detected: Value '<the complete rejected value>' at '<memberName>' failed to satisfy constraint: Member must have length less than or equal to 1024
Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to ". Variable parts, from the request and the model: the rejected value rendered IN FULL (AWS does not elide it, however long it is), the wire member name ('developerUserIdentifier', 'sourceUserIdentifier', 'destinationUserIdentifier') and the modeled maximum (1024).
Emulator: status 400, __type ValidationException, member name and constraint sentence all correct, but the value slot is cut off after roughly 250 characters and an emulator-authored marker is appended, e.g. "Value '<first ~250 chars>... [1025 bytes]' at 'developerUserIdentifier' ...". The ellipsis and the ' [<n> bytes]' suffix appear nowhere in AWS's envelope.
Why: tooling that extracts the rejected value from between "Value '" and "' at '" - the usual way to surface which input broke - gets a mangled value plus emulator vocabulary, and any assertion on AWS's wording fails even though the status and code are right. A caller cannot recover the offending input from the message.
Fix: the shared constraint-report/message formatter used by the cognito-identity validation layer - render the full rejected value into the Value '<...>' slot for string @length violations instead of truncating it and appending a byte count.
Traces: cogid-lookup-developer-identity-user-identifier-length-bounds#task#4 (cluster also covers cogid-lookup-next-token-length-limit#task#4..5) and cogid-merge-source-user-identifier-length-limit#task#4 (cluster also covers cognito-identity-merge-destination-identifier-length-bound#task#4).

=== Cause 3 of 3: DateType timestamps are serialized with sub-millisecond precision ===
AWS: Smithy: DescribeIdentity output CreationDate / LastModifiedDate (and the identity-pool read path that carries the same pair) target DateType, a timestamp. On the wire this JSON (awsJson) protocol serializes DateType as epoch seconds with at most MILLISECOND precision - three fractional digits (e.g. <epochSeconds>.<mmm>) - which is the shape the recorded corpus asserts for these members.
Emulator: serves the same members as epoch seconds with microsecond precision - six or seven fractional digits (e.g. 1796915984.675881) - so even the shape-only assertion on CreationDate / LastModifiedDate fails. The instant itself legitimately differs between the recording and a replay and is NOT the requirement here; the number of fractional digits is.
Why: a client that parses the timestamp with a millisecond-precision formatter (the Java/JS SDK date types, or any strptime with %f bounded to 3 digits) either loses data or fails to parse, and a round-trip of the value back into a request produces a timestamp AWS never emits.
Fix: the timestamp serializer for DateType in the cognito-identity output path (the shared epoch-seconds JSON serializer) - emit at most three fractional digits.
Traces: cogid-delete-identities-member-id-length-bound#task#4 (DescribeIdentity, shape assertion on CreationDate/LastModifiedDate; cluster also covers cogid-describe-identity-id-length-bound#task#3, cognito-identity-describe-identity-id-hex-case-cell#task#3, delete-identities-duplicate-ids-invalid-parameter#task#3) and cogid-create-identity-pool-tag-key-length-bound#task#3 (the identity-pool read path, same member pair, 9 affected steps).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 93 fixtures, 760 steps, 716 passed, 44 mismatched, score 94.2%. All clusters below are net-new (stub_path empty, owned_by empty).

Cause 1 - cogid-credentials-logins-map-entry-bound#task#3, GetCredentialsForIdentity, 400 vs 400, 7 affected steps:
  $.message: value_mismatch (expected "Logins don't match. Please include at least one valid login for this identity or identity pool.", got 'Invalid login token. Not a Cognito token.')
  Status and error code match; only the message class diverges. Both texts are fixed text with no variable parts.

Cause 2 - cogid-lookup-developer-identity-user-identifier-length-bounds#task#4, LookupDeveloperIdentity, 400 vs 400, 3 affected steps:
  $.message: value_mismatch
  expected: "1 validation error detected: Value '<1025-character developerUserIdentifier rendered in full>' at 'developerUserIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1024"
  actual:   "1 validation error detected: Value '<first ~250 characters>... [1025 bytes]' at 'developerUserIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1024"
  cogid-merge-source-user-identifier-length-limit#task#4, MergeDeveloperIdentities, 400 vs 400, 2 affected steps: identical divergence at 'sourceUserIdentifier' (and at 'destinationUserIdentifier' in cognito-identity-merge-destination-identifier-length-bound#task#4) - the value is cut off and '... [1025 bytes]' appended.
  (the 1025-char probe strings are per-run values; the eliding of the value and the appended byte count are the defect)

Cause 3 - cogid-delete-identities-member-id-length-bound#task#4, DescribeIdentity, 200 vs 200, 4 affected steps:
  $.CreationDate: value_mismatch (expected shaped-not-asserted, got 1796915984.675881)
  $.LastModifiedDate: value_mismatch (expected shaped-not-asserted, got 1796915984.675881)
  i.e. the corpus asserts the SHAPE of the value, not the instant, and the emulator's rendering fails it.
  cogid-create-identity-pool-tag-key-length-bound#task#3 (identity-pool read path, 9 affected steps):
  $.CreationDate: value_mismatch (expected 1796142470.161, got 1796915983.7606494)
  $.LastModifiedDate: value_mismatch (expected 1796142470.161, got 1796915983.7606494)
  The recorded instant (1796142470.161) is a per-run value and is not the requirement; the recorded form has three fractional digits while the emulator emits seven.

Model basis: GetCredentialsForIdentity.Logins -> LoginsMap (@length 0..10, key IdentityProviderName @length 1..128, value IdentityProviderToken @length 1..50000), errors include NotAuthorizedException; DeveloperUserIdentifier @length 1..1024 on LookupDeveloperIdentity.DeveloperUserIdentifier and MergeDeveloperIdentities.SourceUserIdentifier/DestinationUserIdentifier; DescribeIdentity output CreationDate/LastModifiedDate -> DateType (timestamp).

## Steps to Reproduce
1. git clone the repo, boot the emulator built from it and replay simparity-wire-aws-v1 (replay_wire_corpus); all three causes reproduce as mismatched steps.
2. Cause 1: create an identity pool with an authenticated role, GetId to mint an identity, then GetCredentialsForIdentity(IdentityId=<identity>, Logins={<an ordinary provider key the identity has no login for>: <token value>}) -> expect HTTP 400 with message "Logins don't match. Please include at least one valid login for this identity or identity pool."; observe 'Invalid login token. Not a Cognito token.' Fixture cogid-credentials-logins-map-entry-bound, step task#3.
3. Cause 2: with client-side parameter validation disabled, call LookupDeveloperIdentity(IdentityPoolId=<pool>, DeveloperUserIdentifier=<1025-character string>) -> expect the envelope to contain the full value between "Value '" and "' at 'developerUserIdentifier'"; observe the value cut off with "... [1025 bytes]". Repeat with MergeDeveloperIdentities(SourceUserIdentifier=<1025 chars>, ...) and with DestinationUserIdentifier. Fixtures cogid-lookup-developer-identity-user-identifier-length-bounds step task#4 and cogid-merge-source-user-identifier-length-limit step task#4.
4. Cause 3: GetId to mint an identity, then DescribeIdentity(IdentityId=<identity>) and inspect the raw JSON body -> expect CreationDate/LastModifiedDate as epoch seconds with at most three fractional digits; observe six-to-seven fractional digits (e.g. 1796915984.675881). Same on the identity-pool read path. Fixtures cogid-delete-identities-member-id-length-bound step task#4 and cogid-create-identity-pool-tag-key-length-bound step task#3.
