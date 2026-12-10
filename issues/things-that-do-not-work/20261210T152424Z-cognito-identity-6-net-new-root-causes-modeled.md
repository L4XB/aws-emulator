Issue-Source: trace-sweep-divergence
Issue-Trace: cogid-create-identity-pool-tag-key-length-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cogid-create-identity-pool-tag-key-length-bound cogid-token-principal-tag-key-length-limit cogid-set-identity-pool-roles-roles-map-entry-bound cogid-set-identity-pool-roles-rule-role-arn-length-bounds cognito-identity-identity-pool-role-rule-claim-length-bound cognito-identity-credentials-for-identity-login-key-length-bound delete-identities-duplicate-ids-invalid-parameter
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity|CreateIdentityPool|4xx->2xx|$.__type
Issue-Key: cognito-identity|CreateIdentityPool|4xx->2xx|$.message
Issue-Key: cognito-identity|CreateIdentityPool|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|CreateIdentityPool|4xx->2xx|status
Issue-Key: cognito-identity|GetOpenIdTokenForDeveloperIdentity|4xx->2xx|$.__type
Issue-Key: cognito-identity|GetOpenIdTokenForDeveloperIdentity|4xx->2xx|$.message
Issue-Key: cognito-identity|GetOpenIdTokenForDeveloperIdentity|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|GetOpenIdTokenForDeveloperIdentity|4xx->2xx|status
Issue-Key: cognito-identity|SetIdentityPoolRoles|4xx->4xx|$.message
Issue-Key: cognito-identity|GetCredentialsForIdentity|4xx->4xx|$.__type
Issue-Key: cognito-identity|GetCredentialsForIdentity|4xx->4xx|$.message
Issue-Key: cognito-identity|GetCredentialsForIdentity|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|DeleteIdentities|4xx->2xx|$.__type
Issue-Key: cognito-identity|DeleteIdentities|4xx->2xx|$.message
Issue-Key: cognito-identity|DeleteIdentities|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|DeleteIdentities|4xx->2xx|status
Issue-Key: cognito-identity|DescribeIdentity|2xx->4xx|$.CreationDate
Issue-Key: cognito-identity|DescribeIdentity|2xx->4xx|$.IdentityId
Issue-Key: cognito-identity|DescribeIdentity|2xx->4xx|$.LastModifiedDate
Issue-Key: cognito-identity|DescribeIdentity|2xx->4xx|status
Issue-Key: cognito-identity|LookupDeveloperIdentity|4xx->2xx|$.__type
Issue-Key: cognito-identity|LookupDeveloperIdentity|4xx->2xx|$.message
Issue-Key: cognito-identity|LookupDeveloperIdentity|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: cognito-identity|LookupDeveloperIdentity|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Trace-Services: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Commit: b72c096d242403404f629a337d72c70afaf66c37

# cognito-identity: 6 net-new root causes - modeled input constraints and identity-access checks are not enforced, so refused requests succeed and mutate state

> _Note: this issue was identified against the code base at commit `b72c096d242403404f629a337d72c70afaf66c37`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIdentityPool

## Description
This issue bundles SIX distinct net-new root causes in the cognito-identity request-admission path, all reached by replaying simparity-wire-aws-v1. All six must be fixed and re-replayed before closing. Common shape: a request AWS refuses at admission time is admitted by the emulator (or refused for the wrong reason / with an incomplete report), and in several cases the admitted request mutates state that AWS never changes.

=== Cause 1 of 6: CreateIdentityPool does not enforce the IdentityPoolTags map-key length constraint ===
AWS: Smithy (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice): CreateIdentityPool.IdentityPoolTags targets IdentityPoolTagsType, whose key targets TagKeysType with @length {min: 1, max: 128} (value TagValueType @length 0..256). A tag key outside that bound is refused at admission with HTTP 400, __type / x-amzn-errortype = ValidationException, and the standard framework constraint envelope for a map-key violation:
  1 validation error detected: Value '<rendered map>' at 'identityPoolTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]
Fixed text of this message class: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to ", ", Member must have length greater than or equal to ", "]". Variable parts, all from the request and the model: the rendered rejected map (entries printed as key=value), the wire member name ('identityPoolTags'), and the two modeled bounds (128 / 1). No identity pool is created.
Emulator: the same request answers HTTP 200 with a created pool - no __type, no message, no x-amzn-errortype header - i.e. the map-key length constraint on IdentityPoolTagsType is never applied.
Why: a client that relies on AWS rejecting an over-long tag key gets a pool whose tags could never exist in AWS; its error path is never exercised here and the same code fails against real AWS, and tag-governance logic keyed on the 128-char key limit silently diverges.
Fix: the CreateIdentityPool input-validation layer for cognito-identity - the shared constraint validator must walk map KEY constraints (not only the map's own @length) for IdentityPoolTagsType and emit the counted ValidationException envelope before the handler creates state.
Traces: cogid-create-identity-pool-tag-key-length-bound#task#1.

=== Cause 2 of 6: GetOpenIdTokenForDeveloperIdentity does not enforce the PrincipalTags map-key length constraint ===
AWS: Smithy: GetOpenIdTokenForDeveloperIdentity.PrincipalTags targets PrincipalTags, a map with @length {min: 0, max: 50} whose key targets PrincipalTagID with @length {min: 1, max: 128}. An over-length principal-tag key is refused with HTTP 400 / ValidationException and the same map-key envelope, with the member name 'principalTags' and the bounds 128 / 1; no token is minted and no developer-identity binding is created.
Emulator: answers HTTP 200 and mints an OpenID token for the request - status, __type, message and x-amzn-errortype all diverge (expected 400 / ValidationException / the envelope above; got 200 and none of them).
Why: principal tags become IAM session tags, so a client is handed a token carrying a tag key AWS would never accept; worse, the admitted call creates identity state (see cause 6, whose divergence sits downstream of this one in the same fixture).
Fix: same constraint-validation layer as cause 1, applied in the GetOpenIdTokenForDeveloperIdentity handler before the identity/token is minted.
Traces: cogid-token-principal-tag-key-length-limit#task#3 (and #task#4).

=== Cause 3 of 6: SetIdentityPoolRoles reports only the FIRST violated constraint on Roles, so the counted envelope undercounts ===
AWS: Smithy: SetIdentityPoolRoles.Roles targets RolesMap - @length {min: 0, max: 2}, key RoleType @length {min: 1, max: 128} with @pattern ^(un)?authenticated$. A three-entry Roles map whose extra key is not 'authenticated'/'unauthenticated' violates TWO modeled constraints at once, and AWS reports BOTH in one envelope, joined by '; ', with the count prefix matching the number of violations:
  2 validation errors detected: Value '<rendered map>' at 'roles' failed to satisfy constraint: Member must have length less than or equal to 2; Value '<rendered map>' at 'roles' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: (un)?authenticated]
Fixed text: the 'N validation error(s) detected: ' prefix with N = number of violations, the 'Value '...' at '...' failed to satisfy constraint: ' frame per violation, the '; ' separator, and each constraint sentence. Variable parts: N, the rendered map (the role names and ARNs the caller sent), the member name 'roles', and the modeled bounds/pattern.
Emulator: HTTP 400 / ValidationException (correct) but only the @length violation is rendered, and the prefix is therefore '1 validation error detected: ' - the map-key constraint sentence (length + ^(un)?authenticated$ pattern) is missing entirely. The emulator validator stops at the first violated constraint instead of collecting every violation on the member.
Why: the count prefix is part of the contract clients and operators read; a caller told '1 validation error detected' fixes the one reported problem, resubmits, and is refused again for the key it was never told about. Tooling that parses the ';'-separated violation list sees one entry where AWS reports two.
Note: the open issue 20261210T025553Z-cognito-identity-setidentitypoolroles-the-rolemappings-length-refusal-omits.md covers a DIFFERENT defect on this operation (the Value '<...>' slot elided for RoleMappings); here the value clause IS rendered and the defect is the dropped second violation on Roles. It does not cover this cause and does not carry this fixture step.
Fix: the SetIdentityPoolRoles validation path / the shared constraint-report builder - accumulate all violations for a member (map @length AND map-key length/pattern) and emit them in one envelope with the matching count prefix.
Traces: cogid-set-identity-pool-roles-roles-map-entry-bound#task#6 (also cogid-set-identity-pool-roles-rule-role-arn-length-bounds#task#10, cognito-identity-identity-pool-role-rule-claim-length-bound#task#8).

=== Cause 4 of 6: GetCredentialsForIdentity authenticates the Logins map before validating it, so a constraint violation is answered NotAuthorizedException ===
AWS: Smithy: GetCredentialsForIdentity.Logins targets LoginsMap - @length {min: 0, max: 10}, key IdentityProviderName @length {min: 1, max: 128}. Modeled input constraints are enforced BEFORE the login is authenticated, so a Logins entry whose provider key exceeds 128 characters is refused with HTTP 400, __type = ValidationException and the map-key envelope naming the member 'logins' with the LoginsMap key bounds ([Member must have length less than or equal to 128, Member must have length greater than or equal to 1]) - never with an authorization error, because the request never reaches the login check.
Emulator: answers HTTP 400 with __type = NotAuthorizedException (and that refusal's message) instead of ValidationException with the constraint envelope - the handler runs login verification first and never applies the LoginsMap key constraint. Status matches; the error code, message and x-amzn-errortype do not.
Why: the two classes have opposite remediations - a ValidationException means 'fix the request', a NotAuthorizedException means 'get a valid login'. A client keyed on the error code retries authentication forever against a request that is simply malformed, and credential-vending code cannot tell a bad input from a rejected identity.
Fix: the GetCredentialsForIdentity handler's ordering - run the modeled input-constraint validation (including map-key constraints) before the login/identity authorization check.
Traces: cognito-identity-credentials-for-identity-login-key-length-bound#task#6 (and #task#7).

=== Cause 5 of 6: DeleteIdentities accepts a duplicate identityIds list and deletes the identities, where AWS refuses the call and changes nothing ===
AWS: Smithy: DeleteIdentities.IdentityIdsToDelete targets IdentityIdList, @length {min: 1, max: 60}, member IdentityId @length 1..55 / @pattern ^[\w-]+:[0-9a-f-]+$; modeled errors include InvalidParameterException (client, HTTP 400). Recorded behavior for a list containing the same identity id twice: HTTP 400, __type / x-amzn-errortype = InvalidParameterException, message fixed text 'List of identityIds contains duplicates.' (no variable parts), and NO identity is deleted - a subsequent DescribeIdentity on an id from that list still answers HTTP 200 with that IdentityId plus its CreationDate/LastModifiedDate.
Emulator: answers HTTP 200 (no __type, no message, no error header) and performs the deletion, so the SECOND divergence in the same fixture follows from it: DescribeIdentity on an identity that must still exist answers HTTP 400 with no IdentityId/CreationDate/LastModifiedDate where AWS answers 200 with them.
Why: this is a destructive accept - a client that AWS protects from a duplicated batch loses the identities here, and the failure is silent (200). Every later call against those identities then diverges, so the blast radius is not limited to the one response.
Fix: DeleteIdentities input validation in the cognito-identity handler - reject a list containing duplicate ids with 400 InvalidParameterException / 'List of identityIds contains duplicates.' before touching identity state (the refusal must be fail-closed: no partial deletion).
Traces: delete-identities-duplicate-ids-invalid-parameter#task#4 (and #task#5) for the accepted delete; delete-identities-duplicate-ids-invalid-parameter#task#6 for the resulting DescribeIdentity divergence.

=== Cause 6 of 6: LookupDeveloperIdentity answers 200 for an identity the caller must not be able to look up ===
AWS: Smithy: LookupDeveloperIdentity takes IdentityPoolId (required) and an optional IdentityId / DeveloperUserIdentifier, and models NotAuthorizedException ('Thrown when a user is not authorized to access the requested resource'). Recorded behavior for a lookup naming an identity that is not accessible under the named pool: HTTP 400 with __type / x-amzn-errortype = NotAuthorizedException and the message fixed text 'You do not have access to this identity' (no variable parts); no identity id or developer-identifier list is returned.
Emulator: answers HTTP 200 and resolves the lookup - status, __type, message and x-amzn-errortype are all absent/divergent.
Hypothesis: in this fixture the preceding over-limit GetOpenIdTokenForDeveloperIdentity (cause 2) was wrongly admitted, so the emulator holds a developer-identity binding AWS never created and the lookup resolves instead of being refused; the requirement stands either way - a lookup of an identity not accessible in the named pool must be refused with NotAuthorizedException.
Why: the operation is an authorization boundary. Returning 200 discloses a developer-user-to-identity mapping the caller has no access to, and a client that depends on the refusal to detect a wrong-pool lookup proceeds with an identity it cannot use.
Fix: the LookupDeveloperIdentity handler's access check - verify the identity belongs to (and is accessible under) the named identity pool and answer NotAuthorizedException otherwise; fixing cause 2 first removes the state that makes this lookup resolvable.
Traces: cogid-token-principal-tag-key-length-limit#task#6 (and #task#7).

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout: 93 fixtures replayed, 760 steps, 716 passed, 44 mismatched, score 94.2%, emulator_up=true, bootstrap_signal=false. The clusters below are net-new (stub_path empty, owned_by empty).

Cause 1 - cogid-create-identity-pool-tag-key-length-bound#task#1, CreateIdentityPool, expected 400 got 200:
  status: expected 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected "1 validation error detected: Value '{<128+1-char key>=over}' at 'identityPoolTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]", got None)
  $headers.x-amzn-errortype: missing (expected the shaped error type, got None)
(the recorded key/value literals are per-run probe values; the envelope, the member name 'identityPoolTags' and the bounds 128/1 are the requirement)

Cause 2 - cogid-token-principal-tag-key-length-limit#task#3, GetOpenIdTokenForDeveloperIdentity, expected 400 got 200 (2 affected steps):
  status: expected 400, got 200
  $.__type: missing (expected 'ValidationException', got None)
  $.message: missing (expected "1 validation error detected: Value '{<129-char key>=tier}' at 'principalTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]", got None)
  $headers.x-amzn-errortype: missing

Cause 3 - cogid-set-identity-pool-roles-roles-map-entry-bound#task#6, SetIdentityPoolRoles, 400 vs 400, $.message diverges (3 affected steps):
  expected: "2 validation errors detected: Value '{authenticated=<arn>, unauthenticated=<arn>, guest=<arn>}' at 'roles' failed to satisfy constraint: Member must have length less than or equal to 2; Value '{...}' at 'roles' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: (un)?authenticated]"
  actual:   "1 validation error detected: Value '{...}' at 'roles' failed to satisfy constraint: Member must have length less than or equal to 2"
(the role ARNs are per-run; the count prefix, the two violation sentences and the '; ' join are the requirement)

Cause 4 - cognito-identity-credentials-for-identity-login-key-length-bound#task#6, GetCredentialsForIdentity, 400 vs 400 (2 affected steps):
  $.__type: value_mismatch (expected 'ValidationException', got 'NotAuthorizedException')
  $.message: value_mismatch (expected the constraint envelope "1 validation error detected: Value '{provider.<128+ char key>=...}' at 'logins' failed to satisfy constraint: Map keys must satisfy constraint: [...]", got the NotAuthorizedException refusal message)
  $headers.x-amzn-errortype diverges with the type.

Cause 5 - delete-identities-duplicate-ids-invalid-parameter#task#4, DeleteIdentities, expected 400 got 200 (2 affected steps):
  status: expected 400, got 200
  $.__type: missing (expected 'InvalidParameterException', got None)
  $.message: missing (expected 'List of identityIds contains duplicates.', got None)
  $headers.x-amzn-errortype: missing
  Downstream, delete-identities-duplicate-ids-invalid-parameter#task#6, DescribeIdentity, expected 200 got 400:
  $.IdentityId: missing (expected the identity named in the refused batch, got None); $.CreationDate / $.LastModifiedDate: missing.

Cause 6 - cogid-token-principal-tag-key-length-limit#task#6, LookupDeveloperIdentity, expected 400 got 200 (2 affected steps):
  status: expected 400, got 200
  $.__type: missing (expected 'NotAuthorizedException', got None)
  $.message: missing (expected 'You do not have access to this identity', got None)
  $headers.x-amzn-errortype: missing

Model basis (services/service-com-amazonaws-cognitoidentity-awscognitoidentityservice/smithy-model/com-amazonaws-cognitoidentity-awscognitoidentityservice.json): IdentityPoolTagsType key TagKeysType @length 1..128; PrincipalTags @length 0..50, key PrincipalTagID @length 1..128; RolesMap @length 0..2, key RoleType @length 1..128 @pattern ^(un)?authenticated$; LoginsMap @length 0..10, key IdentityProviderName @length 1..128; DeleteIdentities.IdentityIdsToDelete -> IdentityIdList @length 1..60, errors include InvalidParameterException (400); LookupDeveloperIdentity errors include NotAuthorizedException.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it, then replay the simparity-wire-aws-v1 corpus (replay_wire_corpus) - all six causes reproduce as mismatched steps.
2. Cause 1: CreateIdentityPool(IdentityPoolName=<valid>, AllowUnauthenticatedIdentities=true, IdentityPoolTags={<129-char key>: 'over'}) with client-side parameter validation disabled -> expect HTTP 400 ValidationException with the 'identityPoolTags' map-key envelope; observe HTTP 200 and a created pool. Fixture cogid-create-identity-pool-tag-key-length-bound, step task#1.
3. Cause 2: create a pool with a DeveloperProviderName, then GetOpenIdTokenForDeveloperIdentity(IdentityPoolId=<pool>, Logins={<devProvider>: <devUserId>}, PrincipalTags={<129-char key>: 'tier'}) -> expect 400 ValidationException naming 'principalTags'; observe 200 with a minted Token. Fixture cogid-token-principal-tag-key-length-limit, step task#3.
4. Cause 3: SetIdentityPoolRoles(IdentityPoolId=<pool>, Roles={'authenticated': <arn>, 'unauthenticated': <arn>, 'guest': <arn>}) -> expect '2 validation errors detected: ...' naming both the @length max 2 and the map-key length/pattern constraint; observe '1 validation error detected: ...' with only the length sentence. Fixture cogid-set-identity-pool-roles-roles-map-entry-bound, step task#6.
5. Cause 4: GetCredentialsForIdentity(IdentityId=<identity>, Logins={<provider key longer than 128 chars>: <token>}) -> expect 400 ValidationException with the 'logins' map-key envelope; observe 400 NotAuthorizedException. Fixture cognito-identity-credentials-for-identity-login-key-length-bound, step task#6.
6. Cause 5: GetId twice (or reuse one identity), then DeleteIdentities(IdentityIdsToDelete=[<id>, <id>]) -> expect 400 InvalidParameterException 'List of identityIds contains duplicates.' and no deletion; observe 200. Then DescribeIdentity(IdentityId=<id>) -> expect 200 with IdentityId/CreationDate/LastModifiedDate; observe 400. Fixture delete-identities-duplicate-ids-invalid-parameter, steps task#4 and task#6.
7. Cause 6: in the fixture cogid-token-principal-tag-key-length-limit, after the token steps, LookupDeveloperIdentity for the identity not accessible under the named pool -> expect 400 NotAuthorizedException 'You do not have access to this identity'; observe 200. Step task#6.
