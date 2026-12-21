Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-websocket-route-selection-expression-required
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-websocket-route-selection-expression-required
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2|CreateApi|4xx->2xx|$.message
Issue-Key: apigatewayv2|CreateApi|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigatewayv2|CreateApi|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 4fb53485d404d3dd8a918f3eba1dc2d005104019

# apigatewayv2 CreateApi accepts a bare $request.body RouteSelectionExpression on a WEBSOCKET API instead of refusing it 400 BadRequestException

> _Note: this issue was identified against the code base at commit `4fb53485d404d3dd8a918f3eba1dc2d005104019`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
One net-new root cause: the apigatewayv2 CreateApi handler performs no validation of RouteSelectionExpression for WEBSOCKET APIs, so an expression whose variable selects the whole message body rather than a field of it is accepted and the API is created.

Cause 1 of 1: CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body') is created instead of refused.
  AWS: a WEBSOCKET API's route selection expression must name a field of the incoming message, not the message body itself. CreateApi with a WEBSOCKET protocol type and a bare body variable is refused with HTTP 400 and the modeled BadRequestException, whose message is 'Unexpected variable in selection expression: <expression>' — the fixed text is 'Unexpected variable in selection expression: ' and the variable part is the rejected expression copied verbatim out of the request's routeSelectionExpression member (here '$request.body'); no API is created, and the same request naming a field of the body (e.g. '$request.body.action') is accepted with HTTP 201. Smithy (com.amazonaws.apigatewayv2#ApiGatewayV2, CreateApi): POST /v2/apis success code 201, errors BadRequestException @httpError 400, ConflictException 409, NotFoundException 404, TooManyRequestsException 429; input member RouteSelectionExpression targets SelectionExpression (jsonName routeSelectionExpression) with no pattern constraint, documented as 'The route selection expression for the API. For HTTP APIs, the routeSelectionExpression must be ${request.method} ${request.path}. ... This property is required for WebSocket APIs.' The 'unexpected variable' rule itself is recorded behavior only — the recorded response is status 400 with body member message 'Unexpected variable in selection expression: $request.body' and an x-amzn-errortype error header.
  Emulator: the call succeeds. The replayed step answered HTTP 201 with the created API representation and no error body at all — $.message is absent and the x-amzn-errortype response header is absent — so no error code and no error message were produced, and the API is left stored with a selection expression AWS cannot represent.
  Why: a client creating a WebSocket API with a malformed route selection expression is told the API is ready. Route selection for every frame on that API is then undefined, the client never takes the error branch its SDK models, and a configuration that real AWS would have rejected at create time fails only later (or silently) at the data plane.
  Fix: RouteSelectionExpression validation in the apigatewayv2 CreateApi handler — reject a WEBSOCKET selection expression whose variable is not a field selector with BadRequestException/400 and the message above, and create nothing on refusal. This is the same guard the sibling UpdateApi path needs.
  Traces: apigatewayv2-websocket-route-selection-expression-required#task#2.

Related open issue that does NOT carry this fixture step's replay key and does not cover this cause: 20261220T170540Z-apigatewayv2-lambda-logs-apigatewayv2-updateapi-accepts-a-bare-request-body-routeselectionexpression.md files the same missing guard on UpdateApi (grounded in a behavioral check, not this wire fixture) and names CreateApi only in passing as sharing the validation; 20261217T015435Z-apigatewayv2-8-net-new-causes-six-control-plane.md covers CreateApi accepting a custom RouteSelectionExpression on an HTTP API, a different protocol type and a different rule. Neither is this WEBSOCKET create-time refusal.

## Evidence
Fixture apigatewayv2-websocket-route-selection-expression-required, step task#2, operation CreateApi (service apigatewayv2):
Expected: HTTP 400 with $.message == 'Unexpected variable in selection expression: $request.body' and an x-amzn-errortype error-type header (shape-asserted).
Actual: HTTP 201; $.message missing (None), x-amzn-errortype header missing (None) — the API was created.
Divergence key: service=apigatewayv2|CreateApi|status=400->201|keys=$.message,$headers.x-amzn-errortype,status.
Message breakdown: fixed text 'Unexpected variable in selection expression: '; variable part is the request's own routeSelectionExpression value.

## Steps to Reproduce
1. Replay fixture apigatewayv2-websocket-route-selection-expression-required against the emulator.
2. Step task#2 issues CreateApi (POST /v2/apis) with ProtocolType='WEBSOCKET' and RouteSelectionExpression='$request.body'.
3. Expected: HTTP 400 BadRequestException with message 'Unexpected variable in selection expression: $request.body' and no API created. Observed: HTTP 201 with the created API body and no error members.
4. Control: the same call with RouteSelectionExpression='$request.body.action' must still be accepted with HTTP 201.
