Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-identity.role-mapping-ambiguous-resolution-deny-blocks-credentials
Issue-Shape-Id: com.amazonaws.cognitoidentity#AWSCognitoIdentityService
Issue-Key: cognito-identity.role-mapping-ambiguous-resolution-deny-blocks-credentials|run#26|AssertionError|assert recheck["Credentials"]["AccessKeyId"].startswith("ASIA"), (
Issue-Commit: 1d9ca4db560513fce13197f0fca92127619d19f0

# cognito-identity: GetCredentialsForIdentity vends a Credentials.AccessKeyId with the literal 'EMULATOR' prefix instead of an STS temporary-credential ('ASIA') key id on the Rules role-mapping re-vend path after an AmbiguousRoleResolution=Deny refusal

> _Note: this issue was identified against the code base at commit `1d9ca4db560513fce13197f0fca92127619d19f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCredentialsForIdentity

## Description
One net-new root cause. This is the only failing behavioral check of this sweep that the replay report marked neither ALREADY FILED nor OWNED by an open issue (9 failures total; the other 8 are OWNED).

=== Cause 1 of 1: the access key id in the credential GetCredentialsForIdentity vends is an emulator literal, not an STS temporary-credential key id ===

AWS: Smithy (com.amazonaws.cognitoidentity#AWSCognitoIdentityService) — GetCredentialsForIdentity{IdentityId required (@length 1..55, @pattern ^[\w-]+:[0-9a-f-]+$), Logins (LoginsMap @length 0..10), CustomRoleArn} -> GetCredentialsForIdentityResponse{IdentityId, Credentials}; modeled errors ExternalServiceException(400), InvalidIdentityPoolConfigurationException(400), InvalidParameterException(400), NotAuthorizedException(403), ResourceConflictException(409), ResourceNotFoundException(404), TooManyRequestsException(429), InternalErrorException(500). Credentials.AccessKeyId targets AccessKeyString, a bare `string` carrying NO @pattern and NO @length, so the key-id SHAPE is recorded behavior only: a real identity pool returns the credential of an sts:AssumeRoleWithWebIdentity session against the role resolved from SetIdentityPoolRoles / its RoleMappings, and the access key id of ANY AWS temporary (session) credential carries the STS temporary-credential key-type prefix 'ASIA' followed by uppercase-alphanumeric body characters — never the long-term 'AKIA' class and never a vendor literal. The recorded response is HTTP 200 with no error envelope. The requirement is the key-type CLASS, i.e. the fixed leading prefix of the key id; the body characters after the prefix, the secret key, the session token, the expiration instant, the identity id and the request id are per-run values and are NOT requirements.

Emulator: the call answers HTTP 200 and a fully populated Credentials envelope, but Credentials.AccessKeyId is a value whose fixed leading text is the literal 'EMULATOR' followed by a random uppercase-alphanumeric body (observed 'EMULATORASS2PE32HEVO' — only the 'EMULATOR' prefix is requirement-relevant; the trailing body is per-run). The check fails on `assert recheck["Credentials"]["AccessKeyId"].startswith("ASIA")` with AssertionError "the mapped login stopped working after the denial". No AWS key-type prefix is present at all, so the vended credential is not a temporary-credential key id of any AWS class.

Scope note — this is specifically the RE-VEND leg after a Deny refusal, and the rest of the Deny feature now behaves: in this same run the rule-matching login WAS vended credentials whose sts:GetCallerIdentity Arn contained ':assumed-role/<rule-role-name>/' (the control assertion passed), and the rule-unmatched login WAS refused with exactly NotAuthorizedException and the message 'The ambiguous role mapping rules for: <provider-name> denied this request.' (fixed text 'The ambiguous role mapping rules for: ' + ' denied this request.'; the single variable part is the role-mapping provider name cognito-idp.<region>.amazonaws.com/<user-pool-id> taken from the pool configuration). Both of those assertions passed, so Rules evaluation and the AmbiguousRoleResolution branch are no longer at fault here; the sole surviving divergence is the key-id class on the credential vended for the still-mapped login after the denial.

Why: clients classify a credential by the key-type prefix of its access key id. SDK/CLI credential-type detection, audit and compliance tooling, and any code that must prove a caller is a role session rather than a long-term key will read a Cognito-vended credential as a non-session, non-AWS credential. Code that fails closed on "this is not a temporary credential" breaks against the emulator; code that asserts the session nature of a Cognito vend passes only by accident. Policy and condition logic keyed on credential type sees the wrong class.

Fix: the shared vended-role-session minting component the cognito-identity GetCredentialsForIdentity handler calls after it resolves the role (including the role resolved through a RoleMappings/Rules match), whose generated access key id is returned verbatim as Credentials.AccessKeyId. It must mint the key id with the STS temporary-credential key-type prefix instead of an emulator literal. Nothing else in this response is at fault: IdentityId matched the requested identity, SecretKey and SessionToken were non-empty, Expiration was in the future, and the status was the recorded 200.

Related open issues that do NOT cover this check (the replay report marked it neither OWNED nor ALREADY FILED, so none of them carries its replay key): 20261028T221339Z-cognito-identity-3-net-new-getcredentialsforidentity-root-causes.md lists this check id, but its recorded replay key for it is a 60 s poll Timeout in _poll_until (the positive rule-matching login never vending at all) — that symptom is gone and the check now fails later, on the key-id class, so that key no longer matches; 20261204T203645Z-cognito-identity-getcredentialsforidentity-vends-credentials-accesskeyid-with-the.md (same symptom on the plain unauthenticated vend path), 20261125T014344Z-cognito-identity-getcredentialsforidentity-vends-a-credentials-accesskeyid-that.md (same symptom, wire corpus), 20261029T071507Z-cognito-identity-getcredentialsforidentity-under-a-token-role-mapping.md (Token role-mapping path), 20261028T040721Z-cognito-identity-cognito-idp-iam-getcredentialsforidentity-vends-an.md (IAM-OIDC-registered-issuer path) and 20261026T234020Z-cognito-identity-a-web-identity-session-still-vends-an-emul-class-accesskeyid.md (AssumeRoleWithWebIdentity session). A single fix in the shared minting component would close this one together with those.

Traces: behavioral check cognito-identity.role-mapping-ambiguous-resolution-deny-blocks-credentials.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 344/353 passed (97.5%), 9 mismatched, 0 errored, 0 skipped, 0 unloadable, bootstrap_signal false (the emulator served; cognito-identity scored 283/289). 8 of the 9 failures are marked OWNED by an open issue; this is the only survivor.

Failing check (mismatch): cognito-identity.role-mapping-ambiguous-resolution-deny-blocks-credentials
  File "check_cognito_identity_role_mapping_ambiguous_resolution_deny_blocks_credentials.py", line 260, in run
    assert recheck["Credentials"]["AccessKeyId"].startswith("ASIA"), (
  AssertionError: the mapped login stopped working after the denial: {'IdentityId': 'us-west-2:<identity-id>', 'Credentials': {'AccessKeyId': 'EMULATORASS2PE32HEVO', 'SecretKey': '<redacted>', 'SessionToken': '<redacted>', 'Expiration': <future instant>}, 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', ...}}}

Expected: HTTP 200 with $.Credentials.AccessKeyId being an STS temporary-credential access key id — fixed key-type prefix 'ASIA' followed by uppercase-alphanumeric body characters (the body is per-run and not asserted).
Actual:   HTTP 200 with $.Credentials.AccessKeyId whose fixed leading text is the literal 'EMULATOR' plus a random body ('EMULATORASS2PE32HEVO'); no AWS key-type prefix.

Controls that isolate the cause, all passing in the same run:
- the matching login (custom:tier Equals 'admin') WAS vended credentials and sts:GetCallerIdentity returned an Arn containing ':assumed-role/<rule-role-name>/', so Rules evaluation and role selection are correct;
- the unmatched login (custom:tier = 'basic') WAS refused with code NotAuthorizedException and message 'The ambiguous role mapping rules for: cognito-idp.<region>.amazonaws.com/<user-pool-id> denied this request.' (HTTP 403), matching AWS exactly — fixed text 'The ambiguous role mapping rules for: ' + ' denied this request.', variable part the provider name from the pool configuration;
- GetId still minted an identity for the unmapped login;
- the post-denial re-vend for the still-mapped admin identity returned HTTP 200 with a populated envelope (no ClientError, no 4xx/5xx), IdentityId equalled the GetId identity, SecretKey and SessionToken were non-empty and Expiration was in the future.
The only divergence left in this scenario is the key-id class.

Deliberately excluded as non-requirements: the key-id body characters after the prefix, the secret key, the session token, the expiration timestamp, the identity id, the user-pool/app-client/role names and the request id — all differ on every run.

## Steps to Reproduce
1. git clone the repo, build and boot the emulator from this checkout.
2. cognito-idp: CreateUserPool with a custom 'tier' String attribute, then CreateUserPoolClient (GenerateSecret=false, ExplicitAuthFlows ALLOW_ADMIN_USER_PASSWORD_AUTH + ALLOW_REFRESH_TOKEN_AUTH). Mint two ID tokens via AdminCreateUser/AdminSetUserPassword/AdminInitiateAuth(ADMIN_USER_PASSWORD_AUTH): one user with custom:tier=admin, one with custom:tier=basic.
3. cognito-identity: CreateIdentityPool(AllowUnauthenticatedIdentities=true, CognitoIdentityProviders=[{ProviderName: 'cognito-idp.<region>.amazonaws.com/<user-pool-id>', ClientId: <client-id>, ServerSideTokenCheck: false}]).
4. iam: create three roles (unauth, auth, tieradmin) whose AssumeRolePolicyDocument allows sts:AssumeRoleWithWebIdentity to Principal {"Federated": "cognito-identity.amazonaws.com"} with Condition StringEquals cognito-identity.amazonaws.com:aud = the identity pool id.
5. SetIdentityPoolRoles(IdentityPoolId=<pool>, Roles={authenticated: <auth arn>, unauthenticated: <unauth arn>}, RoleMappings={'cognito-idp.<region>.amazonaws.com/<user-pool-id>:<client-id>': {Type: 'Rules', AmbiguousRoleResolution: 'Deny', RulesConfiguration: {Rules: [{Claim: 'custom:tier', MatchType: 'Equals', Value: 'admin', RoleARN: <tieradmin arn>}]}}}).
6. GetId + GetCredentialsForIdentity with the admin token (the matching login) — it is vended credentials for the rule role.
7. GetId + GetCredentialsForIdentity with the basic token — it is refused NotAuthorizedException 'The ambiguous role mapping rules for: <provider-name> denied this request.'
8. Call GetCredentialsForIdentity again for the admin identity/token and read $.Credentials.AccessKeyId from the 200 response: AWS returns an STS temporary-credential key id whose fixed prefix is 'ASIA'; the emulator returns one whose fixed prefix is the literal 'EMULATOR' (observed 'EMULATORASS2PE32HEVO').
9. Equivalently, replay the behavioral check cognito-identity.role-mapping-ambiguous-resolution-deny-blocks-credentials; it fails at line 260 on the key-id prefix assertion.
