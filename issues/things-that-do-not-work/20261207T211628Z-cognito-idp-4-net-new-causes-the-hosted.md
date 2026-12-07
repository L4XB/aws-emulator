Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.hosted-ui-authorize-redirects-to-its-login-page-with-the-request-parameters cognito-idp.hosted-ui-authorize-with-an-unlisted-redirect-uri-rejected cognito-idp.hosted-ui-logout-redirects-to-the-sign-out-url-and-ends-the-session cognito-idp.hosted-ui-sign-in-redirects-to-the-callback-with-a-single-use-code cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes cognito-idp.oauth2-pkce-authorization-code-second-exchange-rejected cognito-idp.oauth2-token-revoked-refresh-token-rejected cognito-idp.oauth2-token-undefined-resource-server-scope-rejected cognito-idp.oauth2-token-wrong-client-secret-rejected cognito-idp.openid-configuration-of-a-pool-with-a-prefix-domain-names-its-hosted-endpoints cognito-idp.replica-region-refuses-password-and-device-writes-the-primary-accepts cognito-idp.user-password-auth-id-and-access-tokens-split-identity-and-scope-claims-but-share-sub-and-iss
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.hosted-ui-authorize-redirects-to-its-login-page-with-the-request-parameters|send#12|EgressRefused|with self._opener.open(req, timeout=30) as resp: # customer-built AWS host
Issue-Key: cognito-idp.hosted-ui-authorize-with-an-unlisted-redirect-uri-rejected|send#14|EgressRefused|with self._opener.open(req, timeout=30) as resp: # customer-built AWS host
Issue-Key: cognito-idp.hosted-ui-logout-redirects-to-the-sign-out-url-and-ends-the-session|send#14|EgressRefused|with self._opener.open(req, timeout=30) as resp: # customer-built AWS host
Issue-Key: cognito-idp.hosted-ui-sign-in-redirects-to-the-callback-with-a-single-use-code|send#16|EgressRefused|with self._opener.open(req, timeout=30) as resp: # customer-built AWS host
Issue-Key: cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes|_token#15|EgressRefused|with urllib.request.urlopen(req, timeout=30) as resp:
Issue-Key: cognito-idp.oauth2-pkce-authorization-code-second-exchange-rejected|go#16|EgressRefused|with self.opener.open(req, timeout=30) as resp:
Issue-Key: cognito-idp.oauth2-token-revoked-refresh-token-rejected|_form#16|EgressRefused|with urllib.request.urlopen(req, timeout=30) as resp:
Issue-Key: cognito-idp.oauth2-token-undefined-resource-server-scope-rejected|_token#17|EgressRefused|with urllib.request.urlopen(req, timeout=30) as resp:
Issue-Key: cognito-idp.oauth2-token-wrong-client-secret-rejected|_token#15|EgressRefused|with urllib.request.urlopen(req, timeout=30) as resp:
Issue-Key: cognito-idp.openid-configuration-of-a-pool-with-a-prefix-domain-names-its-hosted-endpoints|run#24|AssertionError|assert host.split(".")[0] == prefix and host != urllib.parse.urlsplit(issuer_url).netloc, (
Issue-Key: cognito-idp.replica-region-refuses-password-and-device-writes-the-primary-accepts|_refusal#32|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: cognito-idp.user-password-auth-id-and-access-tokens-split-identity-and-scope-claims-but-share-sub-and-iss|run#25|AssertionError|assert issuer_labels == want_labels, (
Issue-Commit: a27eed819111c7c061021afbd07ba461868249a0

# cognito-idp: 4 net-new causes — the hosted-UI/OAuth2 prefix domain is not an address the emulator serves, openid-configuration does not name it, an ACTIVE replica Region accepts password/device writes, and the token iss is the bare emulator endpoint

> _Note: this issue was identified against the code base at commit `a27eed819111c7c061021afbd07ba461868249a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
Four net-new root causes in the cognito-idp emulator, all grounded in failing behavioral checks. None of these checks is marked ALREADY FILED or OWNED in the replay report.

=== Cause 1 of 4: the pool's hosted-UI / OAuth2 prefix domain is not an address the emulator serves, so the whole hosted-UI and OAuth2 endpoint surface of a user pool is unreachable (8 checks) ===

AWS: Smithy — CreateUserPoolDomain{Domain @length 1..63 @pattern ^[a-z0-9](?:[a-z0-9\-]{0,61}[a-z0-9])?$, UserPoolId, ManagedLoginVersion?, CustomDomainConfig?, Routing?} -> {CloudFrontDomain, ManagedLoginVersion, Routing}; errors InvalidParameterException(400), ResourceNotFoundException(404), LimitExceededException(400), FeatureUnavailableInTierException(403), OperationNotEnabledException(400), NotAuthorizedException(403), ConcurrentModificationException(400). The host form and the bodies of the hosted endpoints are recorded behavior only — they are not modelled members. Recorded behavior: once a prefix domain exists, that domain serves the pool's hosted-UI and OAuth2 surface on ONE https host: GET {domain}/oauth2/authorize (302 to {domain}/login carrying the request's own response_type, client_id, redirect_uri, scope and state; an unlisted redirect_uri 302s to the domain's error page with error=redirect_mismatch and never to the unlisted URL), GET {domain}/login (200 text/html with a _csrf input and username/password inputs whose form action posts back this client's client_id, redirect_uri and state), the sign-in POST (302 to the registered callback with a single-use code), GET {domain}/logout (302 to the configured sign-out URL and the session ends), POST {domain}/oauth2/token (grant_type=client_credentials returns an access_token carrying the requested resource-server scopes; a PKCE authorization_code is single-use so a second exchange is refused; a revoked refresh_token is refused; an undefined resource-server scope is refused; a wrong client secret is refused with HTTP 401 invalid_client). For an EMULATOR the requirement here is reachability: a pool domain must be an address the emulator is reached on, and the hosted/OAuth2 paths must answer on it.

Emulator: the prefix domain is not served at all. Every request a client builds on the documented host `<prefix>.auth.<region>.amazoncognito.com` leaves the endpoint under test and is refused before anything is sent: `CapabilityNotOffered: the target serves no address for <prefix>.auth.<region>.amazoncognito.com` / `simparity.egress.EgressRefused: egress refused: '<prefix>.auth.<region>.amazoncognito.com' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on`. The prefix in that host is a per-run generated value; the HOST FORM `<prefix>.auth.<region>.amazoncognito.com` and the fact that it is not an emulator address are the divergence. No HTTP status, error code or body is produced, because no request reaches the emulator.

Why: a client that follows the documented path — create a pool, a client with AllowedOAuthFlows, and a prefix domain, then drive /oauth2/authorize, /login, /logout and /oauth2/token on that domain — cannot reach the emulator at all. The entire hosted-UI sign-in, authorization-code and client-credentials plane, including every one of its refusals (redirect_mismatch, single-use code reuse, revoked refresh token, undefined scope, wrong client secret), is untestable and indistinguishable from a service with no OAuth2 surface.

Fix: hosted-UI domain host minting and routing in the cognito-idp crate — the CreateUserPoolDomain / DescribeUserPoolDomain handlers plus the hosted-UI and OAuth2 endpoint routing (/oauth2/authorize, /login, /logout, /oauth2/token, /oauth2/revoke, /oauth2/userInfo): a pool domain must resolve to the address the emulator is reached on, and those paths must answer there with the statuses, redirects and OAuth error codes above. Related OPEN issue 20261125T015700Z-cognito-idp-reopens-the-pool-s-hosted-ui-oauth2-domain.md describes the same host defect but carries only four other check keys (oauth2-token-refresh-grant..., oauth2-userinfo..., deep-cognito-idp-2-token-rotation-revoke-endpoint, set-user-mfa-preference-forbidden-without-authorization); 20261117T112621Z-apigateway-cognito-identity-cognito-idp-the-pool-s.md carries the same refusal under another service heading. Neither carries the eight keys below.

Traces (check ids): cognito-idp.hosted-ui-authorize-redirects-to-its-login-page-with-the-request-parameters, cognito-idp.hosted-ui-authorize-with-an-unlisted-redirect-uri-rejected, cognito-idp.hosted-ui-logout-redirects-to-the-sign-out-url-and-ends-the-session, cognito-idp.hosted-ui-sign-in-redirects-to-the-callback-with-a-single-use-code, cognito-idp.oauth2-client-credentials-token-carries-resource-server-scopes, cognito-idp.oauth2-pkce-authorization-code-second-exchange-rejected, cognito-idp.oauth2-token-revoked-refresh-token-rejected, cognito-idp.oauth2-token-undefined-resource-server-scope-rejected, cognito-idp.oauth2-token-wrong-client-secret-rejected.

=== Cause 2 of 4: the pool's openid-configuration names its hosted OAuth endpoints on a host that is not the pool's prefix domain (1 check) ===

AWS: recorded behavior only — the OIDC discovery document is not a modelled shape. GET {issuer}/.well-known/openid-configuration for a pool that HAS a prefix domain answers 200 application/json with issuer == the URL it is served under, and with authorization_endpoint, token_endpoint, userinfo_endpoint, revocation_endpoint and end_session_endpoint all on ONE https host that IS the pool's prefix domain (first label == the Domain passed to CreateUserPoolDomain) and is therefore a DIFFERENT host from the issuer, at paths /oauth2/authorize, /oauth2/token, /oauth2/userInfo, /oauth2/revoke and /logout respectively.

Emulator: the document's paths and scheme are right and all five endpoints share one https host, but that host's first label is not the pool's prefix domain — the hosted endpoints are published on the API endpoint host rather than on the domain the pool was given: `AssertionError: the hosted endpoints are not on the pool's prefix domain: first label matches False`. So discovery advertises no per-pool hosted domain at all.

Why: a client that bootstraps purely from discovery (the standard OIDC path) never learns the pool's hosted domain. It cannot distinguish a pool with a domain from one without, cannot route hosted-UI traffic to the domain, and any logic keyed on the hosted host (CORS origin, cookie scope, CloudFront/domain-specific behavior) is wrong.

Fix: the openid-configuration document builder in the cognito-idp crate — the hosted endpoint URLs must be minted from the pool's current UserPoolDomain (an address the emulator serves, per Cause 1), not from the issuer/API host, and must remain distinct from the issuer.

Traces (check ids): cognito-idp.openid-configuration-of-a-pool-with-a-prefix-domain-names-its-hosted-endpoints.

=== Cause 3 of 4: an ACTIVE replica Region accepts ChangePassword and AdminUpdateDeviceStatus instead of refusing them with OperationNotEnabledException (1 check) ===

AWS: Smithy — both ChangePassword and AdminUpdateDeviceStatus model OperationNotEnabledException with httpError 400, documented as "This exception is thrown when an operation is not available in the current region or for the current user pool configuration. This can occur when attempting to perform operations that are not supported in secondary replica regions." Recorded behavior: with a multi-Region pool whose replica in another Region is ACTIVE, that replica Region serves READS of a primary-issued access token (GetUser answers 200 with the user's Username and sub) but refuses WRITES: ChangePassword(AccessToken, PreviousPassword, ProposedPassword) and AdminUpdateDeviceStatus(UserPoolId, Username, DeviceKey, DeviceRememberedStatus) each answer HTTP 400 with error code `OperationNotEnabledException` and the message `This operation is not enabled in this region for this User Pool` — that message is entirely fixed text for this error class, with no request- or state-derived parts. Nothing changes: the old password still signs in, the proposed one is refused with NotAuthorizedException / `Incorrect username or password.`, and the device stays `not_remembered`. The identical calls in the PRIMARY Region succeed and take effect.

Emulator: the replica Region accepts the write. ChangePassword against the replica-Region endpoint answers HTTP 200 with an empty body (`{'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}`) instead of 400 OperationNotEnabledException; the request id, date and port in that response are per-run values and are not the requirement. The emulator applies no region-role gate to write operations on a replicated pool.

Why: a client exercising a multi-Region pool sees writes silently succeed in a Region where AWS refuses them. Password and device state diverge between Regions, error handling for OperationNotEnabledException is never exercised, and code that relies on the replica being read-only (failover/DR logic) is validated against behavior AWS does not have.

Fix: region-role enforcement in the cognito-idp crate's replica state plus the ChangePassword and AdminUpdateDeviceStatus handlers — a request served by a Region that holds only a replica of the pool must be refused with OperationNotEnabledException(400) and that fixed message, and must mutate no state; the same guard belongs on the other write operations the model lists OperationNotEnabledException for. Related OPEN issue 20261128T150754Z-cognito-idp-four-causes-not-resolved-auth-flow-device-replica.md carries only the DeleteUserAttributes replica key, not this one.

Traces (check ids): cognito-idp.replica-region-refuses-password-and-device-writes-the-primary-accepts.

=== Cause 4 of 4: USER_PASSWORD_AUTH tokens carry iss = the bare emulator endpoint instead of an issuer naming cognito-idp and the Region (1 check) ===

AWS: recorded behavior only — the iss claim is not a modelled member. InitiateAuth with AuthFlow=USER_PASSWORD_AUTH returns an IdToken and an AccessToken that share one issuer whose scheme is https, whose first two host labels are `cognito-idp` and the Region, and whose path is `/<UserPoolId>` (i.e. the form https://cognito-idp.<region>.<domain>/<poolId>). The check grades the issuer by those labels and the path, never by the domain suffix, host or port — so an emulator may serve any domain, but the issuer must still name the service and the Region.

Emulator: the IdToken's iss is the bare endpoint URL with the pool appended, e.g. its labels are ('https', ['127','0'], '/<poolId>') where AWS's are ('https', ['cognito-idp','<region>'], '/<poolId>'): `AssertionError: IdToken iss '<endpoint>/<poolId>' has labels ('https', ['127','0'], '/<poolId>'), expected ('https', ['cognito-idp','us-west-2'], '/<poolId>')`. The host and port in that value are per-run; the missing `cognito-idp` and Region labels are the divergence.

Why: every JWT validator keyed on the issuer rejects the emulator's tokens — the iss claim is the primary trust anchor for Cognito tokens (API Gateway JWT authorizers, OIDC libraries, JWKS discovery derived from iss). A client cannot validate a token it was just issued, and cross-pool/cross-Region issuer checks are unexercised.

Fix: token issuer construction in the cognito-idp crate's token minting path (shared by InitiateAuth/AdminInitiateAuth/RespondToAuthChallenge and the refresh grant) — the issuer must be built as cognito-idp.<region> plus the serving domain and the pool-id path, and the same value must be used for both the IdToken and the AccessToken and for the JWKS/discovery issuer. Related OPEN issues 20261111T061507Z-cognito-idp-3-net-new-causes-the-id.md, 20261122T054242Z-cognito-idp-3-net-new-causes-id-token.md and 20261125T015700Z-cognito-idp-reopens-the-token-issuer-the-emulator-stamps-into.md describe the same claim for other flows but do not carry this check key.

Traces (check ids): cognito-idp.user-password-auth-id-and-access-tokens-split-identity-and-scope-claims-but-share-sub-and-iss.

## Evidence
Cause 1 (8 checks) — identical pre-flight egress refusal, differing only in the per-run domain prefix (sim2real-hui-authz-…, sim2real-hui-mismatch-…, sim2real-hui-logout-…, sim2real-hui-signin-…, sim2real-m2mscope-…, sim2real-pkce-…, sim2real-revoke-…, sim2real-badscope-…, sim2real-badsecret-…):
```
Error: CapabilityNotOffered: the target serves no address for <prefix>.auth.us-west-2.amazoncognito.com
File "egress.py", line 367, in _hook
  refuse(host, endpoint_host)
File "egress.py", line 317, in refuse
  raise EgressRefused(
simparity.egress.EgressRefused: egress refused: '<prefix>.auth.us-west-2.amazoncognito.com' is not the endpoint under test (127.0.0.1); an emulator run may reach only the emulator. If the host came from a URL the emulator returned, the emulator announces an address other than the endpoint it is reached on
```
Expected: after CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>), the pool's domain is an address the emulator serves and answers there — GET /oauth2/authorize -> 302 to /login on that same host carrying response_type, client_id, redirect_uri, scope and state unchanged; GET /login -> 200 text/html with _csrf, username and password inputs and a form action posting back client_id, redirect_uri and state; an unlisted redirect_uri -> 302 to the domain's error page with error=redirect_mismatch; the sign-in POST -> 302 to the registered callback with a single-use code; GET /logout -> 302 to the configured sign-out URL with the session ended; POST /oauth2/token -> 200 for a client_credentials grant with the requested resource-server scopes in the access token, and refusals for a reused PKCE code, a revoked refresh token, an undefined resource-server scope, and a wrong client secret (HTTP 401, error invalid_client).
Actual: no request is made at all — the documented domain host is outside the endpoint under test, so no status, error code or body exists.

Cause 2 (1 check):
```
File "check_cognito_idp_openid_configuration_of_a_pool_with_a_prefix_domain_names_its_hosted_endpoints.py", line 81, in run
  assert host.split(".")[0] == prefix and host != urllib.parse.urlsplit(issuer_url).netloc, (
AssertionError: the hosted endpoints are not on the pool's prefix domain: first label matches False
```
Expected: the discovery document's authorization_endpoint/token_endpoint/userinfo_endpoint/revocation_endpoint/end_session_endpoint share one https host whose first label equals the Domain passed to CreateUserPoolDomain and which differs from the issuer's host.
Actual: the five endpoints share one https host with the correct paths, but its first label is not the pool's prefix domain — discovery advertises no hosted domain.

Cause 3 (1 check):
```
File "check_cognito_idp_replica_region_refuses_password_and_device_writes_the_primary_accepts.py", line 281, in run
  refused_password = _refusal(lambda: idp_away.change_password(
AssertionError: the call was expected to be refused but returned {'ResponseMetadata': {'RequestId': '…', 'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', …, 'content-length': '2', …}, 'RetryAttempts': 0}}
```
Expected: ChangePassword (and AdminUpdateDeviceStatus) issued to the ACTIVE replica Region -> HTTP 400, code `OperationNotEnabledException`, message `This operation is not enabled in this region for this User Pool` (all fixed text), with no state change: the old password still signs in, the proposed one is refused NotAuthorizedException / `Incorrect username or password.`, and dev:device_remembered_status stays `not_remembered`; the same calls in the primary Region succeed.
Actual: the replica Region answers HTTP 200 with an empty body and applies the write. (RequestId/date/port shown are per-run values, not requirements.)

Cause 4 (1 check):
```
File "check_cognito_idp_user_password_auth_id_and_access_tokens_split_identity_and_scope_claims_but_share_sub_and_iss.py", line 111, in run
  assert issuer_labels == want_labels, (
AssertionError: IdToken iss 'https://127.0.0.1:42843/us-west-2_d1e6e8de4' has labels ('https', ['127', '0'], '/us-west-2_d1e6e8de4'), expected ('https', ['cognito-idp', 'us-west-2'], '/us-west-2_d1e6e8de4')
```
Expected: iss is https, its first two host labels are `cognito-idp` and the Region, its path is /<UserPoolId>, and the AccessToken carries the same iss. The domain suffix, host and port are not graded.
Actual: iss is the bare emulator endpoint with the pool id appended, so the `cognito-idp` and Region labels are absent. (The 127.0.0.1:42843 and the pool id shown are per-run values.)

## Steps to Reproduce
Cause 1:
1. CreateUserPool; CreateUserPoolClient with AllowedOAuthFlowsUserPoolClient=true and AllowedOAuthFlows (code and/or client_credentials), AllowedOAuthScopes, CallbackURLs, SupportedIdentityProviders=[COGNITO] (with GenerateSecret=true for the token-endpoint cases); for the scope cases also CreateResourceServer with a scope.
2. CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>, ManagedLoginVersion=1).
3. Drive the hosted surface on the pool's domain: GET /oauth2/authorize with response_type=code&client_id&redirect_uri&scope&state; GET /login; POST the sign-in form; GET /logout?client_id&logout_uri; POST /oauth2/token with grant_type=client_credentials, with a reused PKCE authorization_code, with a revoked refresh_token, with an undefined resource-server scope, and with a wrong client secret.
   Expected: each is served by the emulator on the pool's domain with the status/redirect/OAuth error above. Actual: the domain host is not an address the emulator serves, so every call is refused at egress and never made.

Cause 2:
1. CreateUserPool; CreateResourceServer; CreateUserPoolClient(GenerateSecret=true, AllowedOAuthFlows=[client_credentials]); CreateUserPoolDomain(Domain=<prefix>, ManagedLoginVersion=1).
2. GET {issuer}/.well-known/openid-configuration where issuer = <cognito-idp endpoint>/<poolId>.
   Expected: authorization_endpoint, token_endpoint, userinfo_endpoint, revocation_endpoint and end_session_endpoint are all on one https host whose first label is <prefix> and which is not the issuer's host. Actual: they are on a single https host that is not the prefix domain.

Cause 3:
1. Create a multi-Region KMS key and replicate it to another Region.
2. CreateUserPool(UserPoolTier=ESSENTIALS, KeyConfiguration=CUSTOMER_MANAGED_KEY with that key, DeviceConfiguration set); CreateUserPoolClient(ALLOW_ADMIN_USER_PASSWORD_AUTH); AdminCreateUser + AdminSetUserPassword(Permanent=true); AdminInitiateAuth to get an AccessToken and DeviceKey; ConfirmDevice.
3. CreateUserPoolReplica(UserPoolId, RegionName=<away>) and wait until ListUserPoolReplicas reports ACTIVE (UpdateUserPoolReplica to ACTIVE if it settles INACTIVE).
4. Against the <away> Region endpoint: GetUser(AccessToken) — expect 200 (read is served) — then ChangePassword(AccessToken, PreviousPassword, ProposedPassword) and AdminUpdateDeviceStatus(UserPoolId, Username, DeviceKey, DeviceRememberedStatus=remembered).
   Expected: both -> 400 OperationNotEnabledException `This operation is not enabled in this region for this User Pool`, nothing changed. Actual: ChangePassword answers 200 and the write is applied.

Cause 4:
1. CreateUserPool; CreateUserPoolClient(ExplicitAuthFlows=[ALLOW_USER_PASSWORD_AUTH, ALLOW_REFRESH_TOKEN_AUTH], GenerateSecret=false); AdminCreateUser(MessageAction=SUPPRESS); AdminSetUserPassword(Permanent=true).
2. InitiateAuth(AuthFlow=USER_PASSWORD_AUTH, AuthParameters={USERNAME, PASSWORD}) and base64-decode the IdToken and AccessToken payloads.
3. Read the iss claim of each.
   Expected: scheme https, first two host labels `cognito-idp` and the Region, path /<UserPoolId>, identical in both tokens. Actual: iss is the bare emulator endpoint with the pool id appended — no `cognito-idp`/Region labels.
