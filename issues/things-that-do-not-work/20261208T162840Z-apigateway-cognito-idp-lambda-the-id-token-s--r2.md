Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-passthrough-to-lambda apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-reach-integration
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-passthrough-to-lambda|run#24|AssertionError|assert not iss_wrong, f"claims.iss {claims['iss']!r} is not the pool's issuer: {iss_wrong}"
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-reach-integration|run#19|AssertionError|assert not iss_wrong, (
Issue-Commit: 2b970d2e45b59abf87e53de21257e72cd5409a1d

# apigateway__cognito-idp__lambda: the ID token's iss claim (surfaced in requestContext.authorizer.claims) names the real AWS host cognito-idp.<region>.amazonaws.com, an address the emulator does not serve

> _Note: this issue was identified against the code base at commit `2b970d2e45b59abf87e53de21257e72cd5409a1d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AdminInitiateAuth

## Description
This issue carries 1 net-new root cause for the apigateway__cognito-idp__lambda group, grounded in 2 failing checks that the replay marked neither ALREADY FILED nor OWNED by an open issue.

Why this is not already covered: open issues 20261122T054242Z-cognito-idp-3-net-new-causes-id-token.md and 20261111T061507Z-cognito-idp-3-net-new-causes-the-id.md ("ID-token iss is the bare emulator endpoint"), 20261125T015700Z-cognito-idp-reopens-the-token-issuer-the-emulator-stamps-into.md (iss = cognito-idp.<region>.localhost:<port>) and 20261125T095227Z-cognito-identity-cognito-idp-the-id-token-admininitiateauth.md (iss = https://127.0.0.1:<port>/<poolId>) all describe the issuer surface, but they are filed against the cognito-idp / cognito-identity__cognito-idp groups, they describe DIFFERENT issuer values than the one this replay shows, and none of them carries either replay key below, so these two checks would otherwise be closed unrun. Open issue 20261023T170254Z-apigateway-cognito-idp-lambda-five-causes-cognito-authorizer.md is about Cognito-authorizer traffic hanging, which is not what these two checks now show (both get a 200 with claims).

Cause 1 of 1: the iss claim the emulator stamps into the ID token is the real AWS endpoint for the pool, not an address the emulator itself serves.
AWS: an ID token minted by a user pool carries iss = https://cognito-idp.<region>.amazonaws.com/<userPoolId>, and that URL is the live issuer — the host serves /<userPoolId>/.well-known/openid-configuration and /<userPoolId>/.well-known/jwks.json, which is how any relying party verifies the token. Smithy: AuthenticationResultType$IdToken is only `@pattern ^[A-Za-z0-9-_=.]+$`, `@sensitive`, doc "Your user's ID token"; the model does not describe JWT claims at all, so for the claim itself this is recorded behavior only (AWS's documented issuer form, plus the recording in which the issuer URL resolves to the service answering the request). For an emulator the requirement is the same URL template with the emulator's OWN authority substituted for the AWS one: scheme://<a host:port the emulator serves, carrying the labels "cognito-idp" and the region>/<userPoolId>, so the issuer, its discovery document and its JWKS are all reachable on the endpoint the client is already talking to. The fixed text of the claim is the "cognito-idp"/region labels and the "/<userPoolId>" path; the host, port and pool id are per-run values taken from the emulator's listener and from the CreateUserPool response, never literals from one recording.
Emulator: the claim arrives as https://cognito-idp.<region>.amazonaws.com/<userPoolId> — the real AWS host. The harness's published-URL check reports: "the emulator published https://cognito-idp.us-west-2.amazonaws.com/us-west-2_eb882f9c0: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". Everything else in the same claim set is right: token_use=id, cognito:username, email, aud=<client id> and sub all match, and the gateway serves 200, so this is confined to the issuer value. (The host and port in the quoted text are that run's listener and are not part of the requirement.)
Why: a client that does what AWS tells it to do with an ID token — read iss, fetch <iss>/.well-known/openid-configuration or <iss>/.well-known/jwks.json, verify the signature, then compare iss against the expected pool — is sent off the emulator to the real AWS endpoint. Against a sealed/offline environment that fetch fails outright; where egress exists it reaches real AWS, which publishes keys that did not sign this token, so verification fails. Every downstream consumer that validates claims out of requestContext.authorizer.claims (JWT middleware, API clients, SDK token verifiers) is therefore unable to verify a token the emulator itself minted and already accepted at the gateway.
Fix: the Cognito token minter in the cognito-idp service — the code that composes the iss claim for the ID/access token returned by AdminInitiateAuth/InitiateAuth — must build the issuer from the emulator's published endpoint resolver (the same component that decides the advertised authority for other published URLs) instead of hard-coding the amazonaws.com authority, keeping the "cognito-idp"/<region> labels and the /<userPoolId> path; the openid-configuration and JWKS routes must be served on that same authority so the published issuer is self-consistent.
Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-passthrough-to-lambda, apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-reach-integration.

## Evidence
Behavioral replay against the emulator built from this checkout: 1225/1283 checks passed (95.5%). The apigateway__cognito-idp__lambda group scored 40/43; of its 3 failures one (apigw-cognito-authorizer-missing-token-not-delivered) is a harness-clock timeout already covered by a resolved issue, leaving the two below.

Verbatim from the replay:

  [mismatch] apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-passthrough-to-lambda
  File "check_...claims_passthrough_to_lambda.py", line 62, in run
    assert not iss_wrong, f"claims.iss {claims['iss']!r} is not the pool's issuer: {iss_wrong}"
  AssertionError: claims.iss 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_eb882f9c0' is not the pool's issuer: the emulator published https://cognito-idp.us-west-2.amazonaws.com/us-west-2_eb882f9c0: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:38497/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

  [mismatch] apigateway__cognito-idp__lambda.apigw-cognito-authorizer-claims-reach-integration
  File "check_...claims_reach_integration.py", line 119, in run
  AssertionError: claims.iss 'https://cognito-idp.us-west-2.amazonaws.com/us-west-2_630db837c' is not the pool's issuer: the emulator published https://cognito-idp.us-west-2.amazonaws.com/us-west-2_630db837c: ... its host is not one of the emulator's own hosts

Both checks assert with ctx.published_url_mismatch(claims["iss"], labels=("cognito-idp", ctx.region), path="/<pool_id>").

Expected: iss is an address the emulator serves, carrying the "cognito-idp" and <region> labels and the /<userPoolId> path (the pool id coming from CreateUserPool), with the pool's openid-configuration and JWKS reachable under it.
Actual: iss = https://cognito-idp.<region>.amazonaws.com/<userPoolId> — the real AWS authority, which the emulator does not serve. The pool ids, host and port quoted above are per-run values; the divergence is the authority, not those values. No status or error code diverges — the gateway answers 200 and all other claims (token_use, cognito:username, email, aud, sub) match.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the two check ids in trace_ids.
2. CreateUserPool + CreateUserPoolClient (ADMIN_USER_PASSWORD_AUTH), AdminCreateUser + AdminSetUserPassword(Permanent=true) with an email attribute.
3. AdminInitiateAuth(AuthFlow=ADMIN_USER_PASSWORD_AUTH) and take AuthenticationResult.IdToken.
4. Base64-decode the token's payload (or route it through a REST API: CreateRestApi, a resource/method with authorizationType=COGNITO_USER_POOLS and providerARNs=[pool arn], an AWS_PROXY Lambda integration that echoes event.requestContext.authorizer.claims, then CreateDeployment and GET the stage URL with the ID token in Authorization).
5. Read the iss claim. Observe https://cognito-idp.<region>.amazonaws.com/<userPoolId> — the real AWS host — instead of an issuer URL on the emulator's own authority; GET <iss>/.well-known/jwks.json does not reach the emulator.
