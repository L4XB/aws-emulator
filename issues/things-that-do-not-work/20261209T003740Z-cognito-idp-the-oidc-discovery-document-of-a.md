Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp.openid-configuration-of-a-pool-with-a-prefix-domain-names-its-hosted-endpoints
Issue-Shape-Id: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Key: cognito-idp.openid-configuration-of-a-pool-with-a-prefix-domain-names-its-hosted-endpoints|run#16|AssertionError|assert doc.get("issuer") == issuer_url, (
Issue-Commit: 1d9ca4db560513fce13197f0fca92127619d19f0

# cognito-idp: the OIDC discovery document of a pool with a prefix domain reports an `issuer` that is not the URL the document is served under, so discovery self-validation fails before the hosted endpoints are even read

> _Note: this issue was identified against the code base at commit `1d9ca4db560513fce13197f0fca92127619d19f0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPoolDomain

## Description
One net-new root cause in the cognito-idp service crate, grounded in one failing behavioral check that the replay report marks neither ALREADY FILED nor OWNED. A fixer must close this ONE cause before submitting.

Cause 1 of 1: GET {issuer}/.well-known/openid-configuration for a user pool that HAS a prefix domain is served (HTTP 200, application/json), but the document's own `issuer` member is NOT the URL the document was fetched from — its host differs from the host the emulator served it on. The check's self-consistency assertion on the discovery document therefore fails before anything about the hosted endpoints is graded.

AWS: recorded behavior only — the OIDC discovery document is not a modelled Smithy shape (Smithy for the surrounding control-plane call: CreateUserPoolDomain{Domain, UserPoolId, ManagedLoginVersion?, CustomDomainConfig?, Routing?} -> {CloudFrontDomain, ManagedLoginVersion, Routing}; errors InvalidParameterException(400), ResourceNotFoundException(404), LimitExceededException(400), NotAuthorizedException(403) — none of which is involved here, the request succeeds). A user pool's token issuer is https://cognito-idp.<region>.<domain>/<userPoolId>; the recording shows that GET {issuer}/.well-known/openid-configuration answers 200 application/json and that the document's `issuer` member is EXACTLY the issuer URL the document is served under (same scheme, same host, same /<userPoolId> path) — this identity is also what OpenID Connect Discovery 1.0 requires of a provider, and it is the invariant the check asserts first. The five hosted endpoints (authorization_endpoint /oauth2/authorize, token_endpoint /oauth2/token, userinfo_endpoint /oauth2/userInfo, revocation_endpoint /oauth2/revoke, end_session_endpoint /logout) then sit on ONE https host that is the pool's prefix domain and so is distinct from the issuer host. For an EMULATOR the requirement is that the issuer it publishes in that document is the address the emulator served the document on (the endpoint under test, or a host it announces as its own on a per-resource listener).

Emulator: the document is served — status 200, content type application/json, so this is NOT a refusal — but `issuer` names a different host from the one it was fetched on: `AssertionError: the issuer is not the URL its discovery document is served under: same host False`. The document is fetched at the pool's issuer path on the cognito-idp endpoint the emulator is reached on, and the `issuer` it returns resolves to a different netloc (the same unserved cognito-idp.<region>.localhost-style issuer the emulator stamps into the `iss` claim). Host and port are per-run values; the divergence is that the published `issuer` is not the address the document was served from.

Why: a client that bootstraps OIDC from discovery — every standard OIDC/JWT library, API Gateway JWT authorizers, AppSync user-pool/OIDC auth, ALB authenticate-oidc — validates that the discovery document's `issuer` equals the issuer it dereferenced, and rejects the provider outright when it does not. Against the emulator that first step fails, so no token can be verified through discovery and nothing downstream of the pool's OIDC surface works, even though the document itself is reachable.

Fix: the openid-configuration document builder in the cognito-idp crate (the component that renders the pool's discovery document, together with the published-issuer computation it shares with the token-minting path). The `issuer` member must be derived from the address the document is served on, so that issuer == the URL the document was fetched from, and jwks_uri plus the hosted authorize/token/userInfo/revoke/logout URLs must be minted relative to that same published issuer and the pool's current UserPoolDomain.

Related OPEN issues, neither of which carries this check's current replay key: 20261207T211628Z-cognito-idp-4-net-new-causes-the-hosted.md carries this check id but keyed on a LATER assertion in the same check (`assert host.split(".")[0] == prefix ...`, the hosted endpoints not being on the prefix domain) — the check now fails EARLIER, on the `issuer` identity assertion, which that issue does not describe; 20261125T015700Z-cognito-idp-reopens-the-token-issuer-the-emulator-stamps-into.md describes the unserved published issuer for pools WITHOUT a domain, where discovery cannot be dereferenced at all, and carries only those other check keys.

Traces (check ids): cognito-idp.openid-configuration-of-a-pool-with-a-prefix-domain-names-its-hosted-endpoints.

## Evidence
Behavioral suite replay (simparity-behavioral-aws-v1) against the emulator built from this checkout: 1183/1268 passed (93.3%), 70 mismatched, 15 errored, 0 skipped, 0 unloadable. cognito-idp 924/980 (94%), 56 failed.

### cognito-idp
#### [mismatch] cognito-idp.openid-configuration-of-a-pool-with-a-prefix-domain-names-its-hosted-endpoints
```
File "check_cognito_idp_openid_configuration_of_a_pool_with_a_prefix_domain_names_its_hosted_endpoints.py", line 68, in run
  assert doc.get("issuer") == issuer_url, (
AssertionError: the issuer is not the URL its discovery document is served under: same host False
```
What the check does, from its source as replayed:
  idp.create_user_pool(...); idp.create_resource_server(...); idp.create_user_pool_client(GenerateSecret=True, AllowedOAuthFlows=['client_credentials'], AllowedOAuthScopes=[<server>/read], AllowedOAuthFlowsUserPoolClient=True); idp.create_user_pool_domain(Domain=<prefix>, UserPoolId=<pool>, ManagedLoginVersion=1)
  issuer_url = ctx.service_url('https://cognito-idp.<region>.amazonaws.com') + '/<poolId>'
  status, kind, body = GET f'{issuer_url}/.well-known/openid-configuration'
  assert (status, kind) == (200, 'application/json')        # PASSES — the document IS served
  assert json.loads(body)['issuer'] == issuer_url           # <-- FAILS here
  # then, never reached: the five hosted endpoints' paths, their single https host, that host's
  # first label == the domain prefix and != the issuer host, and a client_credentials grant at the
  # discovered token_endpoint returning access_token/expires_in/token_type with iss == issuer_url.

Expected (AWS / OIDC Discovery 1.0, as the recording asserts): HTTP 200 application/json whose `issuer` is byte-identical to the issuer URL the document was dereferenced from (scheme https, the cognito-idp service host for the Region, path /<userPoolId>).
Observed (emulator): HTTP 200 application/json (no error status, no error code, no refusal) whose `issuer` has a DIFFERENT netloc from the URL it was served under — the check's diagnostic reports `same host False`, i.e. urlsplit(doc['issuer']).netloc != urlsplit(issuer_url).netloc.

Value provenance: the pool id, the domain prefix, the region and the emulator host/port in this run are per-run values and are not part of the requirement; the requirement is the IDENTITY between the document's `issuer` and the URL the document is served under. No HTTP status, error code or error message diverges here — the response is a successful 200 whose body member is wrong.

Discriminating evidence: the status/content-type assertion immediately before it passes, so the discovery route itself is wired; and the sibling check cognito-idp.openid-configuration-of-a-pool-without-a-domain-names-the-token-issuer-and-endpoints-under-it fails differently (the published issuer host cannot be dereferenced at all) and is OWNED by 20261125T015700Z. The previously recorded failure of THIS check was the later assertion on the hosted endpoints' host (carried by open issue 20261207T211628Z); it now aborts earlier, on the issuer identity.

Smithy citation used (services/service-com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice/smithy-model/com-amazonaws-cognitoidentityprovider-awscognitoidentityproviderservice.json): CreateUserPoolDomain input {Domain required, UserPoolId required, ManagedLoginVersion, CustomDomainConfig, Routing}, output {CloudFrontDomain, ManagedLoginVersion, Routing}. The OIDC discovery document and the issuer host form are NOT modelled — recorded behavior only.

## Steps to Reproduce
0. Clone this checkout, boot the emulator built from it and replay the behavioral check id in trace_ids:
     cognito-idp.openid-configuration-of-a-pool-with-a-prefix-domain-names-its-hosted-endpoints
   It must pass before this issue is submitted as fixed.

1. CreateUserPool(PoolName=<name>).
2. CreateResourceServer(UserPoolId, Identifier=<server>, Name=<server>, Scopes=[{ScopeName:'read', ScopeDescription:'read access'}]).
3. CreateUserPoolClient(UserPoolId, GenerateSecret=true, AllowedOAuthFlows=['client_credentials'], AllowedOAuthScopes=['<server>/read'], AllowedOAuthFlowsUserPoolClient=true).
4. CreateUserPoolDomain(Domain=<prefix>, UserPoolId=<pool>, ManagedLoginVersion=1).
5. GET {issuer}/.well-known/openid-configuration, where {issuer} is the cognito-idp endpoint the emulator is reached on plus /<userPoolId>.
   Expected: 200 application/json and doc['issuer'] == that same URL, character for character.
   Observed: 200 application/json, but doc['issuer'] has a different host from the URL just dereferenced (the check reports `same host False`).

6. Assertions further in the same check that must then also hold (currently unreached):
   - authorization_endpoint/token_endpoint/userinfo_endpoint/revocation_endpoint/end_session_endpoint have paths /oauth2/authorize, /oauth2/token, /oauth2/userInfo, /oauth2/revoke, /logout;
   - all five share ONE https host whose first label is the Domain passed in step 4 and which differs from the issuer host, and that host must be an address the emulator serves;
   - POST to the discovered token_endpoint with HTTP Basic <clientId>:<clientSecret> and grant_type=client_credentials&scope=<server>/read -> 200 with exactly {access_token, expires_in, token_type}, and the access token's claims iss == {issuer}, client_id == the app client id, scope == '<server>/read', token_use == 'access'.

7. Regression guards: pools WITHOUT a domain must keep serving {issuer}/.well-known/openid-configuration and {issuer}/.well-known/jwks.json on an address the emulator is reached on, with the same issuer identity; the `iss` claim of issued ID/access tokens must equal the discovery document's issuer.
8. Re-replay the full behavioral suite and confirm no previously passing cognito-idp check regresses.
