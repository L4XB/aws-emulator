Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 7b569a558dfe221c74e6dae1391b217231c81993

# apigateway__cognito-idp__lambda: a deployed REST stage with a COGNITO_USER_POOLS authorizer never answers an unauthenticated GET, so the check hangs to its budget instead of seeing 401 Unauthorized

> _Note: this issue was identified against the code base at commit `7b569a558dfe221c74e6dae1391b217231c81993`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api GET (deployed REST stage with a COGNITO_USER_POOLS authorizer)

## Description
Cause 1 of 1.

AWS: recorded behavior only for the data-plane answer (API Gateway's authorizer refusals are not modelled as Smithy errors — they are served by the execute-api data plane, not by the apigateway control plane). A GET to a deployed REST stage whose method declares `authorizationType=COGNITO_USER_POOLS` with an authorizer built over the pool's ARN and `identitySource=method.request.header.Authorization`:
  * with NO Authorization header at all, answers HTTP 401 with API Gateway's Unauthorized envelope — body `{"message":"Unauthorized"}` — and does NOT invoke the AWS_PROXY integration;
  * with a token-shaped but unverifiable bearer string, answers HTTP 401 the same way and again does not invoke the integration;
  * with a real IdToken from that pool, answers HTTP 200 carrying the integration's own body.
The fixed text here is the error envelope's `message` value `Unauthorized` and the 401 status; there are no variable parts.

Emulator: the replay never gets any of those three answers. The check ends in `Error: Check timed out after 60.0s` with no response recorded at all. Its first network step is a poll of the deployed stage URL accepting any of 200/401/403, so the hang means the deployed stage's invoke URL served none of those statuses for the whole budget — the request is neither admitted nor refused. Hypothesis: the deployed REST stage's invoke address is not an address the emulator answers on, or the COGNITO_USER_POOLS authorizer path blocks without ever producing a response, which is the same symptom the open issue 20261023T170254Z-apigateway-cognito-idp-lambda-five-causes-cognito-authorizer.md records as 'Cognito-authorizer traffic hangs to the 60 s cap'. That issue does not carry this check's replay key, so this check is not covered by it and is filed here; close them together if they share the cause.

Why: this is the over-permissiveness guard for a private API. A client cannot distinguish 'the authorizer refused me' from 'the gateway is down', and a consumer asserting that an unauthenticated caller is refused gets no answer at all — neither the refusal nor the control case where a valid IdToken reaches the backend can be observed, so nothing about the authorizer's decision is verifiable.

Fix: the execute-api data plane for deployed REST stages in the apigateway service — serving the stage's published invoke address, and the COGNITO_USER_POOLS authorizer evaluation that must produce a 401 'Unauthorized' envelope before the AWS_PROXY integration is invoked.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered.

## Evidence
Expected (the check's first assertion): an unauthenticated `GET <invokeUrl>/secure` answers 401 with a body containing 'unauthorized', and no `BACKEND-INVOKED <marker>` line appears in /aws/lambda/<fn>; the control request carrying the pool IdToken then answers 200 with the backend marker and does log that line.
Actual: `Error: Check timed out after 60.0s` — the deployed stage served no response in 200/401/403 for the duration of the poll, so no status, error code or body was ever recorded. The preceding apigateway control-plane calls (CreateAuthorizer with type=COGNITO_USER_POOLS over the pool ARN, CreateResource, PutMethod, PutIntegration AWS_PROXY, AddPermission, CreateDeployment) all returned without error; the divergence is on the data plane.

## Steps to Reproduce
1. Create a Cognito user pool, app client with ALLOW_ADMIN_USER_PASSWORD_AUTH, and one confirmed user with a permanent password; obtain its IdToken via AdminInitiateAuth.
2. Create a Lambda function that prints a marker and returns a 200 proxy response.
3. Create a REST API; CreateAuthorizer(type='COGNITO_USER_POOLS', providerARNs=[poolArn], identitySource='method.request.header.Authorization'); CreateResource pathPart='secure'; PutMethod(GET, authorizationType='COGNITO_USER_POOLS', authorizerId=...); PutIntegration(type='AWS_PROXY' to the function); AddPermission for execute-api; CreateDeployment to stage 'test'.
4. GET https://<api-id>.execute-api.<region>.<suffix>/test/secure with no Authorization header. AWS answers 401 {"message":"Unauthorized"} and never invokes the function; the emulator returns nothing and the call hangs past the 60 s budget.
5. Repeat with `Authorization: Bearer not-a-real-jwt.at.all` (expect 401) and with the real IdToken (expect 200 carrying the backend marker).
