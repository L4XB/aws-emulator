Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted
Issue-Key: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted|_get#21|Timeout|return r.status_code, r.text
Issue-Finder-Service: com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 734a58ea07a543ae8b82997cfb21046938ef66ce

# apigatewayv2 HTTP API: a route behind a REQUEST authorizer with AuthorizerCredentialsArn reaches no verdict at all — neither the trusted-role 200 nor the untrusted-role 500 is ever served (1 cause)

> _Note: this issue was identified against the code base at commit `734a58ea07a543ae8b82997cfb21046938ef66ce`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAuthorizer

## Description
Cause 1 of 1: an HTTP API whose route is gated by a REQUEST Lambda authorizer carrying AuthorizerCredentialsArn produces no response on any of its routes, so the whole trusted-vs-untrusted credentials-role contract is unobservable. Failing check id: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted (verdict: mismatch).

Related open issues exist but the replay report marked this check neither ALREADY FILED nor OWNED, so none of them carries its replay key: 20261209T095639Z-apigatewayv2-iam-lambda-http-api-lambda-authorizer-with-authorizercredentialsarn-never-answers.md describes the same scenario but is keyed on a different replay point (_settled#21) and the suite does not treat it as owning this failure, and 20261121T045409Z-apigatewayv2-iam-lambda-apigatewayv2-http-api-the-invoke-address-published-for.md covers only the published invoke address for this service, not the authorizer invocation path.

AWS: CreateAuthorizer (Smithy: apigatewayv2 CreateAuthorizer, POST /v2/apis/{ApiId}/authorizers, 201; input members AuthorizerType (required enum, REQUEST), AuthorizerUri, AuthorizerCredentialsArn -> Arn/jsonName authorizerCredentialsArn, AuthorizerPayloadFormatVersion, EnableSimpleResponses, IdentitySource (required), AuthorizerResultTtlInSeconds range 0..3600; errors BadRequestException 400, ConflictException 409, NotFoundException 404, TooManyRequestsException 429). AuthorizerCredentialsArn is the IAM role API Gateway assumes to invoke the authorizer function, so no Lambda resource policy grant for that source ARN is needed. Recorded behavior for the execute-api data plane (not modelled in Smithy): with a credentials role whose trust policy allows sts:AssumeRole for Service apigateway.amazonaws.com and which allows lambda:InvokeFunction on the authorizer function, the authorizer runs, returns the simple response {"isAuthorized": true}, and the protected route is served by its AWS_PROXY integration — HTTP 200 with the integration's own body (here the handler's fixed text "admitted"). With a credentials role API Gateway cannot assume (trust policy naming a different service principal), API Gateway cannot invoke the authorizer and refuses the request with HTTP 500 and the gateway's own envelope body {"message":"Internal Server Error"} — that body is entirely fixed text with no variable parts — while the sibling route carrying AuthorizationType=NONE on the same stage keeps answering 200 from the same integration. Either way the caller gets an answer promptly. GetAuthorizer echoes AuthorizerCredentialsArn unchanged.

Emulator: the check reaches no verdict at all; the suite's entire detail for it is `Error: Check timed out after 60.0s`. No status, no error code and no body is reported for the AuthorizationType=NONE route, the trusted-credentials route or the untrusted-credentials route. Hypothesis: each leg polls the $default stage until it sees three consecutive identical answers, and because neither the 200 from the integration nor the 500 {"message":"Internal Server Error"} authorizer-failure envelope ever materialises, every leg retries until the run budget ends instead of failing on a served value.

Why: a client calling an HTTP API route protected by a credentials-role authorizer hangs instead of being admitted or refused. The entire purpose of AuthorizerCredentialsArn — API Gateway invoking the authorizer under an assumed role rather than through a Lambda resource policy — is unobservable, so a correctly configured authorizer cannot be shown to admit traffic and a misconfigured one cannot be shown to fail closed with 500. Because the unauthorized twin route on the same stage also never answers, a misconfigured authorizer cannot be distinguished from a dead stage.

Fix: the apigatewayv2 execute-api data plane's authorizer invocation path — resolve AuthorizerCredentialsArn, assume that role, invoke the authorizer function, honour EnableSimpleResponses/AuthorizerResultTtlInSeconds=0, dispatch the route's AWS_PROXY integration on isAuthorized=true, and map an authorizer invocation failure (role not assumable by apigateway.amazonaws.com, or no lambda:InvokeFunction) to the gateway's 500 {"message":"Internal Server Error"} response rather than waiting; plus the stage dispatch for the AuthorizationType=NONE sibling route so an unprotected route on the same stage still answers.

Traces: apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted.

## Evidence
Check apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted (verdict: mismatch).

Expected (recorded AWS), for a single function acting as both authorizer and backend on an HTTP API with routes `GET /open` (AuthorizationType=NONE), `GET /trusted` (CUSTOM, authorizer whose AuthorizerCredentialsArn role trusts apigateway.amazonaws.com) and `GET /untrusted` (CUSTOM, authorizer whose AuthorizerCredentialsArn role trusts lambda.amazonaws.com only), all on an AutoDeploy `$default` stage:
  GET {url}/open      -> (200, "admitted")
  GET {url}/trusted   -> (200, "admitted")
  GET {url}/untrusted -> (500, '{"message":"Internal Server Error"}')
  GetAuthorizer(ApiId, AuthorizerId of the trusted authorizer).AuthorizerCredentialsArn == the role ARN passed to CreateAuthorizer
In the expected 500, the status code and the body {"message":"Internal Server Error"} are fixed text — there are no variable parts taken from the request or state. The 200 bodies are the integration handler's own output.

Actual (emulator): the suite reports no response value whatsoever; the complete detail is
  Error: Check timed out after 60.0s
so none of the three routes produced a status, an error code or a body inside the run budget, and the GetAuthorizer assertion is never reached either.

Note on grounding: the run-to-run values in this scenario (api id, generated role/function/api names, the loopback host and port of the stage URL) are environment values and are not part of the requirement; the requirement is that each of the three routes answers, with the statuses and the fixed gateway body above.

## Steps to Reproduce
1. Create an IAM role trusted by lambda.amazonaws.com with logs:CreateLogGroup/CreateLogStream/PutLogEvents, and a python3.12 function with a handler that returns {"isAuthorized": True} when event["type"] == "REQUEST" and otherwise {"statusCode": 200, "headers": {"content-type": "text/plain"}, "body": "admitted"}; wait for the function to be Active.
2. Create two more roles, each with an inline Allow of lambda:InvokeFunction on that function ARN: one trusted by Service apigateway.amazonaws.com ("trusted"), one trusted by Service lambda.amazonaws.com ("untrusted").
3. CreateApi(ProtocolType="HTTP"). For each role, CreateAuthorizer(AuthorizerType="REQUEST", AuthorizerUri=arn:aws:apigateway:{region}:lambda:path/2015-03-31/functions/{fn_arn}/invocations, AuthorizerCredentialsArn=<role>, AuthorizerPayloadFormatVersion="2.0", EnableSimpleResponses=true, IdentitySource=["$request.header.x-caller"], AuthorizerResultTtlInSeconds=0).
4. CreateIntegration(IntegrationType="AWS_PROXY", IntegrationUri=fn_arn, PayloadFormatVersion="2.0"); CreateRoute `GET /trusted` and `GET /untrusted` with AuthorizationType="CUSTOM" bound to the matching authorizer, and `GET /open` with no authorizer.
5. AddPermission on the function for Principal apigateway.amazonaws.com with SourceArn arn:aws:execute-api:{region}:{account}:{api_id}/*/*/* (this covers the routes only, never the authorizers' source ARN).
6. CreateStage(StageName="$default", AutoDeploy=true) and send GET requests with header x-caller: probe to {stage_url}/open, /trusted and /untrusted.
7. Observe that no request is answered at all: AWS answers 200 "admitted" on /open and /trusted and 500 {"message":"Internal Server Error"} on /untrusted.
8. Equivalent: re-replay check apigatewayv2__iam__lambda.http-api-lambda-authorizer-invokes-through-its-credentials-role-only-when-trusted.
