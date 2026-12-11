Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__lambda.http-api-iam-route-body-altered-after-signing-rejected-403
Issue-Key: apigatewayv2__lambda.http-api-iam-route-body-altered-after-signing-rejected-403|run#24|AssertionError|assert refusal == {"message": "Forbidden"}, (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 72325fe5bf93983727132db28ab3a625eb61df6e

# apigatewayv2 HTTP API: an AWS_IAM route refuses a body altered after signing with the SigV4 canonical-string diagnostic instead of the gateway's own {"message":"Forbidden"}

> _Note: this issue was identified against the code base at commit `72325fe5bf93983727132db28ab3a625eb61df6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ExecuteApi

## Description
Cause 1 of 1: the execute-api front door of an HTTP API route whose AuthorizationType is AWS_IAM refuses a request whose body was replaced after the request was signed, but renders the refusal with the generic SigV4 verifier's diagnostic body instead of API Gateway's own Forbidden body. Failing check: apigatewayv2__lambda.http-api-iam-route-body-altered-after-signing-rejected-403.

AWS: recorded behavior only for the data-plane refusal — execute-api itself is not in the apigatewayv2 Smithy model; the modeled part is the route (Smithy: apigatewayv2 CreateRoute member AuthorizationType, enum value AWS_IAM, which puts the route behind SigV4 authorization). AWS answers a signature that does not cover the delivered body with HTTP 403 and the body exactly {"message": "Forbidden"}. That message is entirely fixed text with no variable parts: the gateway deliberately discloses neither the canonical request it derived, nor the string-to-sign, nor the signature it computed.

Emulator: the status is right (403) but the body is the SigV4 verifier's debug envelope. Its fixed text is the sentence "The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details." followed by a "The Canonical String for this request should have been" block and a "The String-to-Sign should have been" block; the variable parts it interpolates are taken from the request and the emulator's own listener — the method, the /_aws/execute-api/<api-id>/<route path> path, the signed header list, the serving host:port, the x-amz-date stamp, the credential scope (<date>/<region>/execute-api/aws4_request) and two SHA-256 hashes. None of that belongs in an API Gateway refusal.

Why: a client or SDK that distinguishes a gateway authorization refusal from a backend error by the gateway's own {"message":"Forbidden"} body sees an unrecognized payload, and an integration test that asserts the documented Forbidden body fails against the emulator while passing on AWS. The leaked canonical string and string-to-sign also expose signing internals that AWS never returns on this path.

Fix: the execute-api front door's AWS_IAM authorizer for apigatewayv2 routes — the component that maps a SigV4 verification failure to a response. A failed verification on an execute-api request must be rendered as the gateway's ForbiddenException body ({"message":"Forbidden"}, 403), not passed through from the shared SigV4 verifier that serves the AWS control-plane endpoints.

Traces: apigatewayv2__lambda.http-api-iam-route-body-altered-after-signing-rejected-403 (the 403 status assertion passes; the body assertion fails).

## Evidence
Expected (AWS): POST to <api-endpoint>/$default/transfers on a route created with RouteKey="POST /transfers", AuthorizationType="AWS_IAM" and an AWS_PROXY Lambda integration, signed for one body but sent with a different body, answers 403 with body exactly {"message": "Forbidden"} and the integration is never invoked (no "served_by" member in the body).

Actual: 403 with body {"message": "The request signature we calculated does not match the signature you provided. Check your AWS Secret Access Key and signing method. Consult the service documentation for details.\n\nThe Canonical String for this request should have been\n'POST\n/_aws/execute-api/<api-id>/transfers\n\ncontent-type:application/json\nhost:<serving host:port>\nx-amz-date:<stamp>\n\ncontent-type;host;x-amz-date\n<sha256>'\n\nThe String-to-Sign should have been\n'AWS4-HMAC-SHA256\n<stamp>\n<date>/<region>/execute-api/aws4_request\n<sha256>'\n"} — the check reports: AssertionError: the refusal body should be the gateway's own Forbidden message.

## Steps to Reproduce
1. Create a Lambda function that echoes {"served_by": "function", "body": <request body>} and grant apigateway.amazonaws.com lambda:InvokeFunction on it for arn:<partition>:execute-api:<region>:<account>:<api-id>/*/*.
2. apigatewayv2 CreateApi(ProtocolType="HTTP"), CreateIntegration(IntegrationType="AWS_PROXY", PayloadFormatVersion="2.0") targeting that function, CreateRoute(RouteKey="POST /transfers", AuthorizationType="AWS_IAM", Target=integrations/<id>), CreateStage(StageName="$default", AutoDeploy=True).
3. SigV4-sign a POST to <stage url>/transfers for body A (service execute-api), then send the signed request with body B instead.
4. Observe the response: status 403 is correct, but the body is the SigV4 canonical-string diagnostic instead of {"message": "Forbidden"}.
5. Re-signing for body B returns 200 from the function, confirming only the refusal rendering diverges.
