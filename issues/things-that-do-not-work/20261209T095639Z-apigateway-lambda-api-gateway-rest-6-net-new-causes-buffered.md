Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__lambda.buffered-proxy-to-a-streaming-function-returns-status-and-headers-without-body apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers apigateway__lambda.lambda-proxy-object-body-or-unknown-key-gets-502-while-numeric-header-passes apigateway__lambda.request-authorizer-missing-identity-source-rejected-while-one-is-declared apigateway__lambda.uncached-request-authorizer-runs-its-function-for-every-request apigateway__lambda.resource-policy-and-lambda-authorizer-decide-together-per-cell apigateway__lambda.streamed-reply-header-maps-merge-listing-a-repeated-pair-once
Issue-Key: apigateway__lambda.buffered-proxy-to-a-streaming-function-returns-status-and-headers-without-body|run#19|AssertionError|assert body == b"", f"the streamed body must not be relayed by a buffered integration; got {body[:200]!r}"
Issue-Key: apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers|run#11|AssertionError|assert shapes == {
Issue-Key: apigateway__lambda.lambda-proxy-object-body-or-unknown-key-gets-502-while-numeric-header-passes|run#23|AssertionError|assert answers == want, f"the reply shapes answered {answers!r}, expected {want!r}"
Issue-Key: apigateway__lambda.request-authorizer-missing-identity-source-rejected-while-one-is-declared|run#30|AssertionError|assert (status, json.loads(body)) == (403, {
Issue-Key: apigateway__lambda.uncached-request-authorizer-runs-its-function-for-every-request|run#32|AssertionError|assert (status, json.loads(body)) == (403, {
Issue-Key: apigateway__lambda.resource-policy-and-lambda-authorizer-decide-together-per-cell|run#17|Timeout|time.sleep(2)
Issue-Key: apigateway__lambda.streamed-reply-header-maps-merge-listing-a-repeated-pair-once|run#20|AssertionError|assert sorted(repeat) == ["extra", "same"], (
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# API Gateway REST: 6 net-new causes - buffered proxy relays a streamed body, imported authorizers are dropped, proxy-response validation and authorizer refusal wording are wrong

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Invoke

## Description
Six net-new root causes in the REST API data plane in front of Lambda. Each is numbered with its own failing check ids.

Cause 1 of 6: a buffered AWS_PROXY integration relays the body of a RESPONSE_STREAM function.
AWS: a REST method with a buffered AWS_PROXY integration invokes the function with RequestResponse. For a function whose InvokeMode is RESPONSE_STREAM the streamed payload is not delivered through this path: the method answers the status code and headers the function declared and an EMPTY body (the stream is reachable only through InvokeWithResponseStream / a function URL in RESPONSE_STREAM mode). Recorded behaviour only for the emptiness of the body; Smithy: lambda InvokeWithResponseStream is the only operation that models an event stream.
Emulator: relays the streamed bytes as the method body.
Why: a client sees a body AWS never delivers, so code that distinguishes buffered from streaming invocation (or that treats a non-empty body as 'streaming worked') takes the wrong branch.
Fix: the REST integration response assembly for AWS_PROXY when the target function's InvokeMode is RESPONSE_STREAM.
Traces: apigateway__lambda.buffered-proxy-to-a-streaming-function-returns-status-and-headers-without-body

Cause 2 of 6: authorizers declared by an imported OpenAPI extension are not created.
AWS: PutRestApi/ImportRestApi processing a document whose components carry securitySchemes with x-amazon-apigateway-authorizer creates those authorizers; GetAuthorizers then lists them, the methods that name them are protected, and a caller with no token gets 401 {"message":"Unauthorized"} while a denied caller gets 403.
Emulator: after the import the authorizers read back as {} (none created), so the methods are unprotected.
Why: an API imported from OpenAPI is served without its authorizers - every route is open.
Fix: the apigateway import handler's handling of the x-amazon-apigateway-authorizer extension.
Traces: apigateway__lambda.imported-authorizer-extension-wires-methods-and-refuses-missing-and-denied-callers

Cause 3 of 6: proxy-response validation misses the error type header and accepts an unknown top-level key.
AWS: for an AWS_PROXY integration the function's return value must be the proxy envelope. A body that is an object rather than a string, and an envelope carrying an unrecognised top-level key, are both malformed: the method answers 502 with body {"message": "Internal server error"} and header x-amzn-ErrorType: InternalServerErrorException. A numeric header value is coerced to its string form and passes with 200.
Emulator: the object body gives 502 but WITHOUT the x-amzn-ErrorType: InternalServerErrorException header, and the envelope with an extra key is accepted and relayed as 200 with the function's body.
Why: clients and SDKs that key off x-amzn-ErrorType cannot classify the gateway failure, and a malformed envelope is served as a success.
Fix: the AWS_PROXY response validator and the gateway-response serializer (error-type header).
Traces: apigateway__lambda.lambda-proxy-object-body-or-unknown-key-gets-502-while-numeric-header-passes

Cause 4 of 6: every Lambda-authorizer refusal uses the explicit-deny wording.
AWS: two distinct 403 bodies exist. A request the returned policy simply does not cover gets {"Message":"User is not authorized to access this resource"}; only a policy with an explicit Deny statement for that method gets {"Message":"User is not authorized to access this resource with an explicit deny"}. Both are 403 with x-amzn-ErrorType: AccessDeniedException; the fixed text is the whole message, nothing in it comes from the request.
Emulator: answers 403 with the explicit-deny wording for a request that is merely uncovered (wrong/absent identity-source key, uncached authorizer, route not named by the policy).
Why: a caller cannot tell a missing grant from a deliberate deny, which is exactly the distinction these messages exist to carry. The same wording defect is filed for the cached/token-authorizer cells as 20261208T053524Z-apigateway-lambda-apigateway-rest-lambda-authorizer-refusals-carry-the-wrong.md; these two cells are not covered by it.
Fix: the REST authorizer evaluation's refusal mapping (policy-not-matched vs explicit-Deny) in the gateway response serializer.
Traces: apigateway__lambda.request-authorizer-missing-identity-source-rejected-while-one-is-declared, apigateway__lambda.uncached-request-authorizer-runs-its-function-for-every-request

Cause 5 of 6: the resource-policy + Lambda-authorizer matrix never completes.
AWS: each cell of (resource policy allow/deny x authorizer allow/deny) answers within the normal request latency - 200 when both allow, 403 otherwise.
Emulator: the check produces no response inside the budget ('Error: Check timed out after 60.0s'), so at least one cell of the matrix never answers.
Why: a caller hangs instead of being allowed or refused.
Fix: the combined resource-policy/authorizer decision path on the REST front door.
Traces: apigateway__lambda.resource-policy-and-lambda-authorizer-decide-together-per-cell

Cause 6 of 6: a header named in both headers and multiValueHeaders is dropped instead of merged.
AWS: when a proxy response names the same header in headers and in multiValueHeaders, the method response lists that name once for the repeated pair and still carries the name's other value from multiValueHeaders, so both distinct values survive.
Emulator: only one of the two names survives (the merge kept 'same' and lost 'extra').
Why: Set-Cookie-style repeated headers silently lose values.
Fix: the proxy-response header merge in the REST integration response path.
Traces: apigateway__lambda.streamed-reply-header-maps-merge-listing-a-repeated-pair-once

## Evidence
Cause 1: AssertionError: the streamed body must not be relayed by a buffered integration; got b'body-that-is-not-relayed' (expected b'').
Cause 2: AssertionError: the imported authorizers read back as {} (expected the authorizers declared by x-amazon-apigateway-authorizer).
Cause 3: AssertionError: the reply shapes answered {'object-body': (502, None, None, b'{"message": "Internal server error"}'), 'number-header': (200, None, '5', b'numbered'), 'extra-key': (200, None, None, b'extra'), ...}, expected {'object-body': (502, 'InternalServerErrorException', ...), 'extra-key': (502, 'InternalServerErrorException', None, b'{"message": "Internal server error"}'), 'number-header': (200, None, '5', b'numbered'), ...} - i.e. the second element is the x-amzn-ErrorType header.
Cause 4: AssertionError: the undeclared route with a wrong key and no header answered 403 '{"Message":"User is not authorized to access this resource with an explicit deny"}' (expected the non-explicit-deny body) and AssertionError: the uncached authorizer's deny for a wrong key answered 403 '{"Message":"User is not authorized to access this resource with an explicit deny"}'.
Cause 5: Error: Check timed out after 60.0s.
Cause 6: AssertionError: a pair given in both maps must appear once beside the name's other value; got ['same'] (expected ['extra', 'same']).

## Steps to Reproduce
Cause 1: create a function with InvokeMode RESPONSE_STREAM, wire it to a REST method as a buffered AWS_PROXY integration, deploy, GET the method - the body must be empty.
Cause 2: PutRestApi with an OpenAPI document whose securitySchemes carry x-amazon-apigateway-authorizer, then GetAuthorizers and call a protected method with no token and with a denied token.
Cause 3: return {statusCode:200, body:{...}} (object body) and {statusCode:200, body:'extra', bogusKey:1} from an AWS_PROXY function; both calls must answer 502 with x-amzn-ErrorType: InternalServerErrorException.
Cause 4: attach a REQUEST authorizer with a declared identity source; call the method with a wrong key and with no header; inspect the 403 body wording.
Cause 5: deploy a stage with both a resource policy and a REQUEST authorizer and call each allow/deny cell.
Cause 6: return headers {'extra':'a','same':'b'} and multiValueHeaders {'same':['c']} and list the response header names.
