Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Commit: 3380d8ce27dcc13133db8100e45726018285743b

# apigateway__cognito-idp__lambda: the COGNITO_USER_POOLS no-token / bad-token negative never reaches a verdict — the check is cut off at the 60 s budget

> _Note: this issue was identified against the code base at commit `3380d8ce27dcc13133db8100e45726018285743b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api GET on a COGNITO_USER_POOLS method

## Description
Cause 1 of 1: a deployed REST stage whose GET method has authorizationType COGNITO_USER_POOLS never answers the unauthenticated probe, so the whole over-permissiveness contract is ungraded.

AWS: recorded behavior only for the end-to-end timing; the recording completes this flow. The contract AWS honours: a request to a method whose authorizationType is COGNITO_USER_POOLS and whose identitySource is method.request.header.Authorization is refused by the authorizer before the integration runs. With NO Authorization header the stage answers HTTP 401 with API Gateway's fixed envelope body {"message":"Unauthorized"} (the text "Unauthorized" is fixed; the envelope carries no values from the request or from state). With a token-shaped string that is not a token of the configured pool the stage answers HTTP 401 the same way. In neither case is the AWS_PROXY Lambda integration invoked, so no handler log line is produced. The identical request carrying a real IdToken from that pool answers HTTP 200 with the integration's body.

Emulator: the check produced no response at all — the replay reports only `Error: Check timed out after 60.0s`. The first probe is a poll that accepts any of 200/401/403 from the deployed stage; it never saw one of those statuses, so nothing downstream (the 401 envelope, the absence of the backend log line, the IdToken control) was ever asserted. Hypothesis (neither the model nor the recording states which): the deployed stage's execute-api front door never answers this GET, or the COGNITO_USER_POOLS authorizer path hangs instead of deciding.

Why: a client cannot tell whether its private API is protected. The one observable that separates "refused at the gateway" from "refused in the response after the backend already ran" is never produced, so an emulator that admits an unauthenticated request to a private API would look identical to one that refuses it.

Fix: the execute-api front door's COGNITO_USER_POOLS authorizer path for a deployed stage — the authorizer decision for a missing/unverifiable Authorization header, its 401 `{"message":"Unauthorized"}` serializer, and whatever makes the deployed stage fail to answer the request inside the budget.

Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered. The two sibling checks in this same service group (apigw-cognito-authorizer-claims-passthrough-to-lambda and apigw-cognito-authorizer-claims-reach-integration) are OWNED by 20261208T162840Z-apigateway-cognito-idp-lambda-the-id-token-s--r2.md, which carries neither this check id nor its replay key; that issue is about the ID token's claims reaching the integration, not about the unauthenticated refusal, so it does not cover this one.

## Evidence
Expected (AWS / the recording): GET /test/secure with no Authorization header -> HTTP 401, body containing API Gateway's fixed "Unauthorized" envelope, and no BACKEND-INVOKED line in /aws/lambda/<fn>; the same GET with "Authorization: Bearer not-a-real-jwt.at.all" -> HTTP 401; the same GET with the pool user's IdToken -> HTTP 200 whose JSON body carries the handler's marker, plus the BACKEND-INVOKED line.

Actual (emulator): no status, no body and no log read were captured. The only output is:
  Error: Check timed out after 60.0s
The check is cut off while polling the deployed stage for the first answer in {200, 401, 403}.

## Steps to Reproduce
1. CreateUserPool + CreateUserPoolClient (ALLOW_ADMIN_USER_PASSWORD_AUTH) + AdminCreateUser + AdminSetUserPassword, then AdminInitiateAuth to get an IdToken.
2. CreateRestApi; CreateAuthorizer type=COGNITO_USER_POOLS, providerARNs=[pool ARN], identitySource=method.request.header.Authorization.
3. CreateResource pathPart=secure; PutMethod GET authorizationType=COGNITO_USER_POOLS with that authorizerId; PutIntegration type=AWS_PROXY to a Lambda function; lambda AddPermission for execute-api; CreateDeployment stageName=test.
4. GET https://<api>/test/secure with no Authorization header, then with "Authorization: Bearer not-a-real-jwt.at.all", then with the real IdToken.
5. Observe that the stage never answers 200/401/403 and the check is cut off at the 60 s budget.
6. Re-replay: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
