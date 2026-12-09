Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__lambda.http-proxy-parameter-mapping-rewrites-path-from-route-and-headers-from-body-and-stage apigatewayv2__lambda.lambda-proxy-response-mapping-removes-a-function-header-and-rewrites-the-status apigatewayv2__lambda.websocket-authorizer-result-ttl-rejected-and-each-connect-reauthorizes apigatewayv2__lambda.websocket-authorizer-usage-identifier-key-meters-a-keyless-connect-unknown-key-rejected apigatewayv2__lambda.websocket-disconnect-event-reports-the-close-code-and-reason apigatewayv2__lambda.websocket-http-proxy-route-relays-the-backend-reply-only-with-a-route-response apigatewayv2__lambda.websocket-integration-response-chosen-by-the-lambda-error-message
Issue-Key: apigatewayv2__lambda.http-proxy-parameter-mapping-rewrites-path-from-route-and-headers-from-body-and-stage|run#23|AssertionError|assert got == want, f"the mapped route's backend saw {got!r}, expected {want!r}"
Issue-Key: apigatewayv2__lambda.lambda-proxy-response-mapping-removes-a-function-header-and-rewrites-the-status|_refusal#7|AssertionError|raise AssertionError(f"expected a refusal, the call succeeded: {result!r}")
Issue-Key: apigatewayv2__lambda.websocket-authorizer-result-ttl-rejected-and-each-connect-reauthorizes|_refusal#10|AssertionError|raise AssertionError("CreateAuthorizer with a result TTL on a WebSocket API succeeded")
Issue-Key: apigatewayv2__lambda.websocket-authorizer-usage-identifier-key-meters-a-keyless-connect-unknown-key-rejected|run#37|AssertionError|assert refused == 403, f"a connect metered under an unknown key got {refused!r}, expected 403"
Issue-Key: apigatewayv2__lambda.websocket-disconnect-event-reports-the-close-code-and-reason|run#29|AssertionError|assert deleted == want, f"$disconnect after DeleteConnection reported {deleted!r}, expected {want!r}"
Issue-Key: apigatewayv2__lambda.websocket-http-proxy-route-relays-the-backend-reply-only-with-a-route-response|run#18|AssertionError|assert reply == {"method": "POST", "path": "/inbound/relay", "body": frame}, (
Issue-Key: apigatewayv2|CreateIntegrationResponse|BadRequestException
Issue-Commit: 70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b

# apigatewayv2: 7 net-new causes - parameter mapping ignored, invalid response-parameter and WebSocket authorizer inputs accepted, $disconnect close code wrong, HTTP_PROXY route 500s, Lambda integration response keys refused

> _Note: this issue was identified against the code base at commit `70ba9b30ff737e251ece75b1ccb68cd2f4d57d0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIntegration

## Description
Seven net-new root causes across the apigatewayv2 HTTP and WebSocket surfaces in front of Lambda. Each is numbered with its own failing check ids.

Cause 1 of 7: HTTP API parameter mapping is not applied.
AWS: an integration's RequestParameters map (Smithy: apigatewayv2 CreateIntegration/UpdateIntegration member RequestParameters, 'a key-value map specifying parameters to be mapped') rewrites the request before it reaches the backend: overwrite:path can be built from the route key, and overwrite:header.<name> from $request.body.<json-pointer> and $stageVariables.<name>.
Emulator: the backend receives the unmapped request - the configured path and no mapped headers.
Why: a client's routing and header contract silently disappears; backends receive requests AWS would have rewritten.
Fix: the HTTP API request parameter-mapping stage of the integration request path.
Traces: apigatewayv2__lambda.http-proxy-parameter-mapping-rewrites-path-from-route-and-headers-from-body-and-stage

Cause 2 of 7: ResponseParameters keyed by a status code outside 200-599 is accepted.
AWS: response parameters are keyed by a selection status code; a key must be a valid HTTP status code (/[1-5]\d{2}/ within the supported range) and response-parameter mapping is only supported on HTTP_PROXY integrations, so '199' with overwrite:statuscode is refused with BadRequestException (400). Only for a non-Lambda integration is the status-code form enforced.
Emulator: CreateIntegration/UpdateIntegration answers 201 and stores ResponseParameters {'199': {'overwrite:statuscode': '202'}}.
Why: a template that AWS rejects is deployed, and the stored mapping can never fire, so the rewrite the client expects never happens and no error says why.
Fix: the apigatewayv2 integration validation for ResponseParameters keys/targets.
Traces: apigatewayv2__lambda.lambda-proxy-response-mapping-removes-a-function-header-and-rewrites-the-status

Cause 3 of 7: CreateAuthorizer accepts AuthorizerResultTtlInSeconds on a WebSocket API.
AWS: authorizer result caching is a REST/HTTP concept; on a WebSocket API (ProtocolType WEBSOCKET) a REQUEST authorizer carrying AuthorizerResultTtlInSeconds is refused with BadRequestException (400) and every $connect re-runs the authorizer.
Emulator: the authorizer is created.
Why: a client believes its authorizer result is cached (or that an unsupported field was honoured) and gets behaviour AWS never offers.
Fix: the CreateAuthorizer/UpdateAuthorizer validation, keyed on the API's ProtocolType.
Traces: apigatewayv2__lambda.websocket-authorizer-result-ttl-rejected-and-each-connect-reauthorizes

Cause 4 of 7: a WebSocket connect metered under an unknown usage identifier key completes the handshake.
AWS: when a WebSocket authorizer declares an IdentityValidationExpression/usage identifier key and the connect presents a key that names no usage plan, the handshake is refused with HTTP 403 and the socket is never upgraded.
Emulator: answers 101 and upgrades the connection.
Why: an unauthorised client gets a live socket.
Fix: the $connect authorization path on the WebSocket front door (usage-identifier-key resolution before the upgrade).
Traces: apigatewayv2__lambda.websocket-authorizer-usage-identifier-key-meters-a-keyless-connect-unknown-key-rejected

Cause 5 of 7: the $disconnect event does not report the close code and reason.
AWS: after ApiGatewayManagementApi DeleteConnection the $disconnect route is invoked with requestContext.disconnectStatusCode 1000 and disconnectReason 'Connection Closed Normally' - a service-initiated normal closure. 1005 means 'no status received' and is not what AWS reports here.
Emulator: reports code 1005 and reason null.
Why: handlers that branch on the close code (normal vs abnormal closure) take the wrong branch and cannot log a reason.
Fix: the WebSocket connection teardown that builds the $disconnect event (close code/reason for a DeleteConnection-initiated close).
Traces: apigatewayv2__lambda.websocket-disconnect-event-reports-the-close-code-and-reason

Cause 6 of 7: a WebSocket HTTP_PROXY route with a route response answers 'Internal server error'.
AWS: a WebSocket route with an HTTP_PROXY integration and a declared route response relays the backend's reply to the client - here the backend's report of POST /inbound/relay with the frame as its body.
Emulator: the client receives {'connectionId': ..., 'message': 'Internal server error', 'requestId': ...} - the gateway's own 500 envelope.
Why: WebSocket HTTP_PROXY routes are unusable; the backend is either never called or its reply is discarded.
Fix: the WebSocket HTTP_PROXY integration request/response path and its route-response gating.
Traces: apigatewayv2__lambda.websocket-http-proxy-route-relays-the-backend-reply-only-with-a-route-response

Cause 7 of 7: CreateIntegrationResponse refuses a regex IntegrationResponseKey on a Lambda integration.
AWS: for a WebSocket Lambda (AWS/AWS_PROXY) integration the IntegrationResponseKey may be a selection-expression regex such as /Missing item .*/, matched against the Lambda error message; the status-code form '[1-5][0-9]{2}' is required only for non-Lambda integrations - which is exactly what the message AWS returns says.
Emulator: refuses with BadRequestException 'IntegrationResponseKey for non-Lambda Integration must be a valid status code of format \'[1-5]([0-9]|\\d){2}\'. Current value is /Missing item .*/' even though the integration IS a Lambda integration.
Why: error-driven WebSocket integration responses cannot be configured at all.
Fix: the CreateIntegrationResponse validation - choose the key grammar from the integration's type instead of always applying the non-Lambda rule.
Traces: apigatewayv2__lambda.websocket-integration-response-chosen-by-the-lambda-error-message

## Evidence
Cause 1: AssertionError: the mapped route's backend saw (200, {'path': '/configured', 'order': None, 'tier': None}), expected (200, {'path': '/rewritten/<route-id>', 'order': '<from body>', 'tier': '<from stage variable>'}).
Cause 2: AssertionError: expected a refusal, the call succeeded: {... 'HTTPStatusCode': 201 ... 'ResponseParameters': {'199': {'overwrite:statuscode': '202'}} ...}.
Cause 3: AssertionError: CreateAuthorizer with a result TTL on a WebSocket API succeeded (expected BadRequestException 400).
Cause 4: AssertionError: a connect metered under an unknown key got 101, expected 403.
Cause 5: AssertionError: $disconnect after DeleteConnection reported {'code': 1005, 'reason': None}, expected {'code': 1000, 'reason': 'Connection Closed Normally'}.
Cause 6: AssertionError: the relay route answered {'message': 'Internal server error', ...}; expected the backend's report of POST /inbound/relay with the frame as its body.
Cause 7: botocore.errorfactory.BadRequestException: An error occurred (BadRequestException) when calling the CreateIntegrationResponse operation: IntegrationResponseKey for non-Lambda Integration must be a valid status code of format '[1-5]([0-9]|\d){2}'. Current value is /Missing item .*/ - raised for a Lambda integration, where AWS accepts the regex key.

## Steps to Reproduce
Cause 1: create an HTTP API route with an HTTP_PROXY integration whose RequestParameters set overwrite:path from the route key and overwrite:header.* from $request.body and $stageVariables; call it and read what the backend saw.
Cause 2: CreateIntegration (AWS_PROXY, payload 2.0) with ResponseParameters {'199': {'overwrite:statuscode': '202'}} - must be refused.
Cause 3: CreateApi ProtocolType WEBSOCKET, then CreateAuthorizer REQUEST with AuthorizerResultTtlInSeconds - must be refused.
Cause 4: configure a WebSocket authorizer with a usage identifier key and connect presenting an unknown key - must get 403.
Cause 5: connect, then ApiGatewayManagementApi DeleteConnection, and read the $disconnect event's requestContext.
Cause 6: add a WebSocket route with an HTTP_PROXY integration and a route response, send a frame and read the reply.
Cause 7: CreateIntegration (AWS_PROXY to Lambda) on a WebSocket API, then CreateIntegrationResponse with IntegrationResponseKey '/Missing item .*/'.
