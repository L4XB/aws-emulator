Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others
Issue-Key: apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others|run#19|AssertionError|assert missing == (401, _UNAUTHORIZED), f"no Authorization header got {missing!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Commit: a581af116b07bad1fb358ac3bab13ec6f20042ed

# apigateway__cognito-idp: the REST API Unauthorized gateway response body carries a trailing newline

> _Note: this issue was identified against the code base at commit `a581af116b07bad1fb358ac3bab13ec6f20042ed`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Cause 1 of 1: a request with no Authorization header to a method whose authorizer was imported as a cognito_user_pools security definition is refused 401, but the emulator's response body is not byte-identical to API Gateway's — it ends in a newline the gateway never sends.

AWS: a REST API method wired to a COGNITO_USER_POOLS authorizer with identitySource method.request.header.Authorization answers a request that omits that header with HTTP 401 and the UNAUTHORIZED gateway response body, rendered from the built-in template {"message":$context.error.messageString}. The whole body is exactly the 26 bytes {"message":"Unauthorized"} — fixed text, no variable part, and no trailing whitespace or newline. Recorded behavior only: the data-plane gateway-response body is not described by the API Gateway Smithy model (the model covers only the control plane), and the recording shows the 401 with that exact body.

Emulator: the same request is refused with the right status (401) but the body is {"message":"Unauthorized"}\n — the identical JSON object with a line feed appended. The assertion that compares the (status, body) pair to (401, '{"message":"Unauthorized"}') fails on the extra byte alone; the surrounding assertions in the check (the imported authorizer's shape, the method wiring, the 200 with claims, the forged-signature 403) are not what broke.

Why: a client that compares the refusal body byte-for-byte, hashes it, checks Content-Length, or feeds it to a strict JSON reader that rejects trailing content sees a body AWS never produces. The same serializer renders every gateway response, so every 4xx/5xx body the data plane emits is one byte longer than AWS's.

Fix: the API Gateway data-plane gateway-response serializer — it must write the rendered template with no terminator appended, and set Content-Length to the rendered length.

Traces: apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others.

## Evidence
Check apigateway__cognito-idp.imported-cognito-authorizer-extension-admits-pool-tokens-and-refuses-others, line 73:
  assert missing == (401, _UNAUTHORIZED), f"no Authorization header got {missing!r}"
  AssertionError: no Authorization header got (401, '{"message":"Unauthorized"}\n')

Expected (AWS): status 401, body '{"message":"Unauthorized"}'
Actual (emulator): status 401, body '{"message":"Unauthorized"}\n'

Fixed text: {"message":"Unauthorized"} in full. Variable parts: none. The divergence is the appended '\n'.

## Steps to Reproduce
1. CreateUserPool, CreateUserPoolClient (ALLOW_ADMIN_USER_PASSWORD_AUTH), AdminCreateUser + AdminSetUserPassword, AdminInitiateAuth to get an ID token.
2. ImportRestApi with a Swagger doc whose securityDefinitions declare x-amazon-apigateway-authtype: cognito_user_pools and x-amazon-apigateway-authorizer providerARNs: [<pool arn>], securing GET /me (mock integration).
3. CreateDeployment stageName=live.
4. GET <stage url>/me with NO Authorization header.
5. Observe the response body: AWS returns '{"message":"Unauthorized"}', the emulator returns the same JSON followed by a newline.
