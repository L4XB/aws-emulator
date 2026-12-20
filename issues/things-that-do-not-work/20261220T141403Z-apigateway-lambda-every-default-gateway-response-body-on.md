Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda.apigw-lambda-authorizer-error-and-bad-policy-both-return-configuration-error apigateway__lambda.apigw-request-authorizer-nested-map-context-value-rejected-500 apigateway__lambda.greedy-proxy-resource-routes-every-depth-beneath-it-to-the-function apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers
Issue-Key: apigateway__lambda.apigw-lambda-authorizer-error-and-bad-policy-both-return-configuration-error|run#20|AssertionError|assert text == '{"message":null}', (
Issue-Key: apigateway__lambda.apigw-request-authorizer-nested-map-context-value-rejected-500|run#13|AssertionError|assert text == '{"message":null}', f'expected the default 500 body \'{{"message":null}}\', got {text[:300]!r}'
Issue-Key: apigateway__lambda.greedy-proxy-resource-routes-every-depth-beneath-it-to-the-function|run#22|AssertionError|assert (status, text) == want, (
Issue-Key: apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers|run#20|AssertionError|assert got == (401, _UNAUTHORIZED), f"GET {path} without {header} answered {got!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 92d4d920837f03fb70dcb4fc2d8702b69f0cdff6

# apigateway__lambda: every default gateway-response body on the Lambda-integration paths is served with a trailing newline AWS does not send (401 Unauthorized, 404 RESOURCE_NOT_FOUND, 500 {"message":null})

> _Note: this issue was identified against the code base at commit `92d4d920837f03fb70dcb4fc2d8702b69f0cdff6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: the execute-api data plane terminates every DEFAULT (non-customised) gateway-response body with a single LF that AWS does not send. Four failing apigateway__lambda checks hit it on three different GatewayResponseType values, so this is one serializer defect and not four. None of these four checks is marked ALREADY FILED or OWNED in the replay report. It is the same defect reported for the apigateway heading in the sibling issue filed in this same pass; it is filed separately because it belongs to a different service heading and takes its own verdict.

AWS: recorded behavior only for the body bytes (the Smithy model defines the surface — PutGatewayResponse.responseType targets GatewayResponseType, whose values include UNAUTHORIZED, RESOURCE_NOT_FOUND and AUTHORIZER_CONFIGURATION_ERROR; statusCode is constrained ^[1-5]\d\d$ — but not the default body bytes). The recordings show each body as a bare JSON object with NO terminating newline:
  * 401 UNAUTHORIZED: '{"message":"Unauthorized"}' — entirely fixed text.
  * 500 AUTHORIZER_CONFIGURATION_ERROR (an authorizer that raises, and one that returns a context value AWS refuses, e.g. a nested map): '{"message":null}' — entirely fixed text, with a JSON null, not a string.
  * 404 RESOURCE_NOT_FOUND for a method-less parent resource: '{"message":"No method found matching route <route> for http method <VERB>."}' — the fixed text is 'No method found matching route ', ' for http method ' and the terminating '.'; <route> is the requested path segment(s) taken from the request (here the path part under the stage, without a leading slash) and <VERB> is the request's HTTP method. Neither is a per-run value: both come straight from the request.

Emulator: each of these is answered with the correct status, error type and text, plus one appended byte 0x0A. Replay output, verbatim: 'expected the exact default AUTHORIZER_CONFIGURATION_ERROR body for the raising authorizer, got '{"message":null}\n''; 'expected the default 500 body '{"message":null}', got '{"message":null}\n''; 'GET on the method-less parent /library answered 404 '{"message":"No method found matching route library for http method GET."}\n''; 'GET /tok without Authorization answered (401, '{"message":"Unauthorized"}\n')'.

Why: a client that compares the refusal body byte-for-byte, hashes it, or reads Content-Length / $context.responseLength for it sees one byte more than AWS sends, so every fixture, contract test and length assertion pinned to AWS's refusal body fails. Because this is the body AWS serves for the whole pre-integration refusal family, the off-by-one shows on every 401/404/500 the gateway itself authors. It also masks the contracts these checks exist to pin — greedy {proxy+} routing at every depth, imported-authorizer wiring, and the equivalence of a raising authorizer with a bad-policy authorizer — because each fails on the body before reaching them.

Fix: the gateway-response serializer on the execute-api invoke path of the apigateway service crate — the component that renders a default (non-customised) GatewayResponseType body must emit the JSON object with NO terminating LF, and the responseLength / Content-Length it reports must equal that byte count. The DEFAULT_5XX path in the same crate already serves its body unterminated, so make the default-4XX/named-response path agree with it rather than the reverse.

Traces: apigateway__lambda.apigw-lambda-authorizer-error-and-bad-policy-both-return-configuration-error (500), apigateway__lambda.apigw-request-authorizer-nested-map-context-value-rejected-500 (500), apigateway__lambda.greedy-proxy-resource-routes-every-depth-beneath-it-to-the-function (404), apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers (401).

## Evidence
Cause 1 — four failing checks, one byte of difference each.

check apigateway__lambda.apigw-lambda-authorizer-error-and-bad-policy-both-return-configuration-error:
  AssertionError: expected the exact default AUTHORIZER_CONFIGURATION_ERROR body for the raising authorizer, got '{"message":null}\n'
  Expected (real AWS): 500 '{"message":null}'
  Actual (emulator):   500 '{"message":null}\n'

check apigateway__lambda.apigw-request-authorizer-nested-map-context-value-rejected-500:
  AssertionError: expected the default 500 body '{"message":null}', got '{"message":null}\n'
  Expected (real AWS): 500 '{"message":null}'
  Actual (emulator):   500 '{"message":null}\n'

check apigateway__lambda.greedy-proxy-resource-routes-every-depth-beneath-it-to-the-function:
  AssertionError: GET on the method-less parent /library answered 404 '{"message":"No method found matching route library for http method GET."}\n'
  Expected (real AWS): (404, '{"message":"No method found matching route library for http method GET."}')
  Actual (emulator):   the identical 404 body with one 0x0A appended.
  Note: the three greedy probes before it (GET /library/shelf, PUT /library/shelf/row-2/book-9.txt, DELETE /library/a/b/c/d/e) all reached the function correctly, so only the refusal body diverges. In this message 'library' and 'GET' are values taken from the request path and method; the surrounding sentence and the terminating period are fixed text.

check apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers:
  AssertionError: GET /tok without Authorization answered (401, '{"message":"Unauthorized"}\n')
  Expected (real AWS): (401, '{"message":"Unauthorized"}')
  Actual (emulator):   (401, '{"message":"Unauthorized"}\n')

In all four the HTTP status and error type match; the ONLY divergence is the appended 0x0A.

## Steps to Reproduce
500 AUTHORIZER_CONFIGURATION_ERROR:
1. CreateRestApi (REGIONAL); create a Lambda whose handler raises, and a second whose REQUEST authorizer returns an Allow policy with a context value that is a nested map.
2. CreateAuthorizer for each, PutMethod authorizationType=CUSTOM, PutIntegration, CreateDeployment.
3. Call either method -> AWS: 500, x-amzn-ErrorType: AuthorizerConfigurationException, body exactly '{"message":null}' with no newline. Emulator: the same plus one LF.

404 RESOURCE_NOT_FOUND:
1. CreateRestApi (REGIONAL); CreateResource pathPart='library' under root (NO method on it); CreateResource pathPart='{proxy+}' under it; PutMethod ANY authorizationType=AWS_IAM on the greedy resource with an AWS_PROXY integration to a Lambda; add the lambda:InvokeFunction permission; CreateDeployment stageName='edge'.
2. Signed GET {invoke-url}/edge/library (the method-less parent) -> AWS: 404 with body exactly '{"message":"No method found matching route library for http method GET."}' and no newline. Emulator: the same plus one LF.

401 UNAUTHORIZED:
1. ImportRestApi a document carrying an x-amazon-apigateway-authorizer extension (TOKEN and REQUEST), deploy a stage.
2. GET the gated path with no Authorization / no x-key header -> AWS: 401 with body exactly '{"message":"Unauthorized"}' and no newline. Emulator: the same plus one LF.
