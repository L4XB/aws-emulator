Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others
Issue-Key: apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others|run#9|AssertionError|assert shapes == [("pool", "COGNITO_USER_POOLS", [pool_arn], "method.request.header.Authorization")], (
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# apigateway__cognito-idp: ImportRestApi drops the x-amazon-apigateway-authorizer COGNITO_USER_POOLS extension, so the imported API has no authorizer

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportRestApi

## Description
Cause 1 of 1: an OpenAPI document whose securityDefinitions carry x-amazon-apigateway-authorizer of type cognito_user_pools is imported without the authorizer.
AWS: ImportRestApi reads the x-amazon-apigateway-authorizer extension on a security definition and creates the corresponding authorizer on the imported API: GetAuthorizers then lists one entry with the definition's name, type 'COGNITO_USER_POOLS', providerARNs = [the user pool ARN from the extension] and identitySource 'method.request.header.Authorization'; the method that references the security definition is wired with authorizationType 'COGNITO_USER_POOLS' and that authorizer's id, so the deployed stage admits the pool's ID token and refuses others.
Emulator: GetAuthorizers on the imported API returns an empty collection (the check reads the imported authorizer back as []), so nothing is wired and the whole token-admission/refusal behaviour behind it is unreachable.
Why: importing an OpenAPI document is the main way APIs are provisioned (SAM, CDK, exported-then-reimported definitions). Dropping the authorizer silently turns an authenticated API into an unauthenticated one — every method that relied on the pool is served without a token.
Fix: the ImportRestApi/PutRestApi extension ingest — create authorizers from x-amazon-apigateway-authorizer (type cognito_user_pools: providerARNs from the extension, identitySource from the security definition's name/in/header) and bind each referencing method's authorizationType/authorizerId to it. Related but NOT covering: open issue 20261209T095639Z-apigateway-lambda-api-gateway-rest-6-net-new-causes-buffered.md lists dropped imported authorizers for the apigateway__lambda heading (TOKEN/REQUEST authorizers); this check is reported under apigateway__cognito-idp with no owner and covers the COGNITO_USER_POOLS form.
Traces: apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others.

## Evidence
Behavioral suite: '### apigateway__cognito-idp' 0/1 (0%), [mismatch], not 'ALREADY FILED' and not 'OWNED by':

  assert shapes == [('pool', 'COGNITO_USER_POOLS', [pool_arn], 'method.request.header.Authorization')] -> AssertionError: the imported authorizer reads back as []

The document imported declares the security definition 'pool' with x-amazon-apigateway-authorizer naming the user pool ARN; the check then expects GET /me to be wired COGNITO_USER_POOLS to that authorizer's id. The pool ARN, API id and user name are per-run values; the presence of the authorizer and the method wiring are the requirement.

## Steps to Reproduce
1. git_clone(), then run_behavioral_suite().
2. Create a Cognito user pool, then ImportRestApi an OpenAPI document whose securityDefinitions include {'pool': {type: 'apiKey', name: 'Authorization', in: 'header', 'x-amazon-apigateway-authtype': 'cognito_user_pools', 'x-amazon-apigateway-authorizer': {type: 'cognito_user_pools', providerARNs: [<pool arn>]}}} and whose GET /me references it.
3. Call GetAuthorizers on the imported API. Expect one COGNITO_USER_POOLS authorizer with the pool ARN and identitySource method.request.header.Authorization, and GetMethod on /me wired to it; actual: no authorizers at all.
