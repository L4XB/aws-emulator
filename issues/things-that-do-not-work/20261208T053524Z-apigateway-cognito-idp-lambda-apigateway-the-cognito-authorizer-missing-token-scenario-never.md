Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered
Issue-Key: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered|_stays_absent#20|Timeout|time.sleep(interval_s)
Issue-Commit: 6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492

# apigateway: the Cognito-authorizer missing-token scenario never reaches a verdict (check killed at the 60 s budget)

> _Note: this issue was identified against the code base at commit `6a759531f1ce5cc19e9f5ef4c8ad69a8475f9492`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
execute-api:Invoke

## Description
Cause 1 of 1: a REST stage behind a COGNITO_USER_POOLS authorizer never settles, so the missing-token refusal is unobservable.
AWS: recorded behavior only — the recorded scenario completes well inside the budget: a request to a method protected by a Cognito user-pool authorizer that carries no identity-source token is refused at the gateway (401 'Unauthorized' with x-amzn-ErrorType UnauthorizedException), and the backend function is NEVER invoked, which the check proves by the absence of its 'BACKEND-INVOKED <marker>' line.
Emulator: the check is cut off — 'Check timed out after 60.0s' — so the emulator never produces the state the recording shows (no refusal and/or no observable evidence that the backend did not run). Nothing after the timeout point is served.
Why: a client gets neither AWS's refusal nor a response at all; worse for this check's purpose, an unservable path cannot be distinguished from an overly permissive one, so the 'token missing ⇒ backend never ran' guarantee is unverifiable.
Fix: whichever leg of the scenario stalls — the execute-api front door's COGNITO_USER_POOLS authorizer path for a request with no identity source, and the stage/function observability it depends on. Diagnosis beyond 'no verdict within the budget' is not available from the replay output.
Traces: apigateway__cognito-idp__lambda.apigw-cognito-authorizer-missing-token-not-delivered. Open issues 20261029T070719Z-apigatewayv2-cognito-idp-lambda-an-http-api-route.md and 20261117T112621Z-apigateway-cognito-identity-cognito-idp-the-pool-s.md describe neighbouring Cognito-authorizer gaps but neither carries this check's replay key.

## Evidence
Replay output for the check: 'Error: Check timed out after 60.0s' — the check (SERVICES = apigateway, cognito-idp, lambda; GROUP overly-permissive) never reached any assertion, so no status, code or body was produced where the recording produces a gateway refusal with no backend invocation.

## Steps to Reproduce
1. Create a Cognito user pool and a REST API method with a COGNITO_USER_POOLS authorizer over an AWS_PROXY Lambda integration that prints 'BACKEND-INVOKED <marker>'; deploy a stage.
2. GET the method with NO identity-source header.
3. The scenario does not complete within 60 s: no gateway refusal and no evidence about the backend is ever observable.
