Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking
Issue-Key: apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking|run#27|AssertionError|assert text == '{"message":"Unauthorized"}', (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 92d4d920837f03fb70dcb4fc2d8702b69f0cdff6

# apigateway__dynamodb__lambda: the default 401 Unauthorized gateway-response body from an identityValidationExpression refusal is served with a trailing newline AWS does not send

> _Note: this issue was identified against the code base at commit `92d4d920837f03fb70dcb4fc2d8702b69f0cdff6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: the execute-api data plane terminates the default UNAUTHORIZED gateway-response body with a single LF that AWS does not send. The check is listed under the apigateway__dynamodb__lambda heading and is not marked ALREADY FILED or OWNED in the replay report. It is the same serializer defect reported for the apigateway heading in the sibling issue filed in this same pass; it is filed separately because it belongs to a different service heading and takes its own verdict.

AWS: recorded behavior only for the body bytes (the Smithy model defines the surface — PutGatewayResponse.responseType targets GatewayResponseType, whose values include UNAUTHORIZED, and statusCode is constrained ^[1-5]\d\d$ — but not the default body bytes). The recording shows that when a TOKEN authorizer's identityValidationExpression does not match the presented token, API Gateway refuses the request BEFORE invoking the authorizer function and answers 401 with body exactly '{"message":"Unauthorized"}', with nothing after the closing brace. The whole JSON object is FIXED text; there is no variable part taken from the request or from state, and the token that failed the expression is never echoed. The only request-derived fact is the 401 status.

Emulator: the same refusal is answered 401 with the same text plus one appended 0x0A. Replay output, verbatim: expected the default 401 body '{"message":"Unauthorized"}', got '{"message":"Unauthorized"}\n'.

Why: a client comparing the refusal body byte-for-byte, hashing it, or reading Content-Length / $context.responseLength sees one byte more than AWS sends, so a fixture or contract test pinned to AWS's 401 body fails. The check also exists to prove the authorizer function is NOT invoked (it counts its own invocations in DynamoDB); that assertion is never reached because the body comparison fails first, so a divergence in the no-invoke contract would stay hidden behind this one byte.

Fix: the gateway-response serializer on the execute-api invoke path of the apigateway service crate — the component that renders the default UNAUTHORIZED body must emit the JSON object with NO terminating LF, and the responseLength / Content-Length it reports must equal that byte count.

Traces: apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking.

## Evidence
check apigateway__dynamodb__lambda.apigw-token-authorizer-identity-validation-expression-rejects-without-invoking:
  AssertionError: expected the default 401 body '{"message":"Unauthorized"}', got '{"message":"Unauthorized"}\n'

  Expected (real AWS): '{"message":"Unauthorized"}' (26 bytes)
  Actual (emulator):   '{"message":"Unauthorized"}\n' (27 bytes)
  Difference: the single trailing LF; the 401 status matches.

Fixed text vs variable parts: the entire object '{"message":"Unauthorized"}' is fixed text for the UNAUTHORIZED response type — the rejected token, the authorizer name and the identityValidationExpression never appear in it, so no per-run value is part of this comparison.

## Steps to Reproduce
1. CreateRestApi (REGIONAL). Create a Lambda function that records each invocation (e.g. an ADD on a fixed DynamoDB key) and always returns Allow.
2. CreateAuthorizer type=TOKEN, identitySource='method.request.header.Authorization', identityValidationExpression set to a regex the probe token will NOT match.
3. PutMethod authorizationType=CUSTOM with that authorizerId, PutIntegration (MOCK or AWS_PROXY), method/integration responses, CreateDeployment.
4. GET {invoke-url}/{stage}/<path> with an Authorization header whose value fails the expression.
   AWS: 401 with body exactly '{"message":"Unauthorized"}' and no newline, and the authorizer function's invocation counter is unchanged.
   Emulator: the same 401 with one LF appended.
