Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudwatch__lambda.metrics-elbv2-apigw-rest-api-lambda-authorizer-denied-403-counts-4xx-not-5xx
Issue-Key: apigateway__cloudwatch__lambda.metrics-elbv2-apigw-rest-api-lambda-authorizer-denied-403-counts-4xx-not-5xx|run#13|AssertionError|assert (status, body) == (403, _DENY_BODY), (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 92d4d920837f03fb70dcb4fc2d8702b69f0cdff6

# apigateway__cloudwatch__lambda: the 403 authorizer-deny gateway-response body is served with a trailing newline AWS does not send, so the metric-attribution check never reaches its 4xx/5xx assertions

> _Note: this issue was identified against the code base at commit `92d4d920837f03fb70dcb4fc2d8702b69f0cdff6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutGatewayResponse

## Description
Cause 1 of 1: the execute-api data plane terminates the 403 explicit-deny gateway-response body with a single LF that AWS does not send. The check is listed under the apigateway__cloudwatch__lambda heading and is not marked ALREADY FILED or OWNED in the replay report. It is the same serializer defect reported for the apigateway heading in the sibling issue filed in this same pass; it is filed separately because it belongs to a different service heading and takes its own verdict.

AWS: recorded behavior only for the body bytes (the Smithy model defines the gateway-response surface — PutGatewayResponse.responseType targets GatewayResponseType, whose values include ACCESS_DENIED; statusCode is constrained ^[1-5]\d\d$ — but not the default body bytes). The recording shows a request refused by a Lambda authorizer's explicit Deny answered 403 with body exactly '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}', with nothing after the closing brace. The entire JSON object is FIXED text (note the capital 'M' in "Message", unlike the lower-case "message" of the other default bodies); no part of it is derived from the request or from state. The only request-derived fact is the 403 status.

Emulator: the deny is answered with the right status and the right text plus one appended 0x0A. Replay output, verbatim: deny 0: 403 b'{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}\n', expected 403 b'{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}'.

Why: a client comparing the refusal body byte-for-byte, hashing it, or reading Content-Length / $context.responseLength sees one byte more than AWS sends. Here it also has a second-order cost: the check fails on the very first of seven deny probes, so the downstream contract it exists to pin — that an authorizer-denied 403 is counted in the stage's 4XXError CloudWatch metric and NOT in 5XXError — is never exercised at all, and any additional divergence in that metric attribution stays hidden behind this one byte.

Fix: the gateway-response serializer on the execute-api invoke path of the apigateway service crate — the component that renders the authorizer explicit-deny (ACCESS_DENIED) body must emit the JSON object with NO terminating LF, and the responseLength / Content-Length it reports must equal that byte count.

Traces: apigateway__cloudwatch__lambda.metrics-elbv2-apigw-rest-api-lambda-authorizer-denied-403-counts-4xx-not-5xx.

## Evidence
check apigateway__cloudwatch__lambda.metrics-elbv2-apigw-rest-api-lambda-authorizer-denied-403-counts-4xx-not-5xx:
  AssertionError: deny 0: 403 b'{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}\n', expected 403 b'{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}'

  Expected (real AWS): 403 with body b'{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}'
  Actual (emulator):   the same 403 and text with one 0x0A appended.
  Difference: the single trailing LF. The status (403) matches; the five allow probes that precede the deny probes were served, so the authorizer wiring itself works.

Fixed text vs variable parts: the whole JSON object is fixed text for this refusal class — key 'Message' (capital M) plus the sentence 'User is not authorized to access this resource with an explicit deny in an identity-based policy'. Nothing in it comes from the request, the principal or the stage, so there is no per-run value involved in this divergence.

## Steps to Reproduce
1. CreateRestApi (REGIONAL); create a Lambda TOKEN/REQUEST authorizer that returns Allow for one credential and an explicit Deny for another; CreateAuthorizer; PutMethod authorizationType=CUSTOM with that authorizerId; PutIntegration (AWS_PROXY to a Lambda) plus method/integration responses; CreateDeployment.
2. Issue 5 requests the authorizer allows (served 200) and then 7 requests it denies.
3. On the first denied request: AWS answers 403 with body exactly '{"Message":"User is not authorized to access this resource with an explicit deny in an identity-based policy"}' and no newline; the emulator answers the same with one LF appended.
4. (Not reached because of step 3.) GetMetricStatistics on AWS/ApiGateway 4XXError and 5XXError for the stage — the 7 denies must count as 4XXError and not 5XXError.

## Resolution
Coverage only — there is no code change, because the trailing newline no longer has a producer on
this path. The data plane renders every refusal through one writer
(`src/service/invoke/gateway_refusal.rs::refusal_rendering`, which renders either the response
type's own default template through `default_refusal_body` or a developer's customization through
`rendered_gateway_template`) and sends it through
`src/service/invoke/wire_response.rs::response_with`, which sets `content-length` to the rendered
body's own length and appends nothing after the document; the sibling report filed in the same
pass (`20261220T141403Z-apigateway-execute-api-every-default-gateway-response-body.md`) closed the
one producer of the appended byte, and the replay of this issue's unit passes, metric attribution
included.

What was missing was the check for THIS refusal class. The `403` an evaluation of a `CUSTOM`
authorizer's returned policy worded is rendered under the IAM-shaped `Message` member rather than
the `message` member every other gateway response carries, and the suites that assert it either
read the PARSED `Message` (`tests/all/stage_authorizer_deny_sentence.rs` and its siblings) or
assert the body without the length the answer announces
(`tests/all/stage_authorizer_refusal_counts_as_a_client_error.rs`) — so a byte appended past that
document, or a `content-length` disagreeing with it, would have failed no test. Pinned now by
`tests/all/authorization_refusal_body_ends_at_the_document.rs::an_authorization_refusal_ends_at_its_document_and_announces_its_length`,
whose rows span the shapes of the denying statement (the invoked method's own ARN, the api's own
wildcard, every resource, a `Deny` beside an `Allow` of the same method), the other outcome of the
same evaluation (a document allowing another method only), the admitted call of the same method,
and both forms of a `PutGatewayResponse` customization of `ACCESS_DENIED` (one stating no
terminator and one whose own text ends in a line terminator) — asserting each whole body verbatim,
that nothing follows the document, and the `content-length` of the document alone.
