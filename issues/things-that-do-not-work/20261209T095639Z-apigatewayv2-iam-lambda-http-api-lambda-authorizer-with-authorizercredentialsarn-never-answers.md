Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted
Issue-Key: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted|_settled#21|Timeout|time.sleep(1 if streak else 2)
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# HTTP API Lambda authorizer with AuthorizerCredentialsArn never answers: the trusted/untrusted credentials-role scenario hangs for the whole budget

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Cause 1 of 1: a request-authorizer that API Gateway must invoke through its AuthorizerCredentialsArn role produces no response at all.

AWS: an HTTP API Lambda authorizer declared with AuthorizerCredentialsArn is invoked by API Gateway using that role (Smithy: apigatewayv2 CreateAuthorizer member AuthorizerCredentialsArn, 'Specifies the required credentials as an IAM role for API Gateway to invoke the authorizer'). When the role trusts apigateway.amazonaws.com and may invoke the function, the authorizer runs and the route answers 200; when it may not, API Gateway cannot invoke the authorizer and the route is refused 500 with x-amzn-ErrorType: AuthorizerConfigurationException - either way the caller gets an answer promptly.
Emulator: no response is produced inside the 60s budget ('Error: Check timed out after 60.0s'); the route neither admits nor refuses.
Why: a caller hangs. The difference between a trusted and an untrusted authorizer role - the whole point of AuthorizerCredentialsArn - is unobservable.
Fix: the apigatewayv2 authorizer invocation path (assume the credentials role, invoke, and map an invocation failure to the 500 AuthorizerConfigurationException gateway response instead of waiting).
Traces: the failing check below. Note the neighbouring address-publication defect for this service is already filed as 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md; this hang is a separate cause not covered by it.

## Evidence
Check apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted:

Error: Check timed out after 60.0s

No status, no error code and no body were served for either the trusted or the untrusted credentials-role cell.

## Steps to Reproduce
1. Create a function to act as a REQUEST authorizer and an IAM role that trusts apigateway.amazonaws.com with lambda:InvokeFunction on it.
2. Create an apigatewayv2 HTTP API with that authorizer, setting AuthorizerCredentialsArn to the role, and a route protected by it.
3. Call the route; then remove the invoke grant from the role and call again.
4. Observe no response at all; AWS answers 200 in the trusted case and 500 AuthorizerConfigurationException in the untrusted case.
