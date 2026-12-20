Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__lambda__logs.update-websocket-api-rejects-an-unexpected-selection-variable-and-keeps-the-old-expression
Issue-Key: apigatewayv2__lambda__logs.update-websocket-api-rejects-an-unexpected-selection-variable-and-keeps-the-old-expression|_error#7|AssertionError|raise AssertionError(f"real AWS refuses this call, but it succeeded and returned {result!r}")
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 53d9e38e4cacd6cefbc99a1cae7350cf928477c3

# apigatewayv2: UpdateApi accepts a bare $request.body RouteSelectionExpression on a WEBSOCKET API instead of refusing it 400 BadRequestException

> _Note: this issue was identified against the code base at commit `53d9e38e4cacd6cefbc99a1cae7350cf928477c3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
One net-new root cause, grounded in the single non-owned failing check of this service heading.

Cause 1 of 1: UpdateApi re-points a live WEBSOCKET API's route selection expression at the whole request body and the emulator accepts it.
  AWS: a WEBSOCKET API's route selection expression must name a field of the message, not the message body itself. UpdateApi(ApiId=<websocket api>, RouteSelectionExpression="$request.body") is refused with HTTP 400 BadRequestException and the message "Unexpected variable in selection expression: $request.body" — the fixed text is "Unexpected variable in selection expression: " and the variable part is the rejected expression copied verbatim from the request; the API keeps the expression it already had, and the same update naming a body field (e.g. "$request.body.type") is accepted and read back by GetApi. Smithy (com.amazonaws.apigatewayv2#ApiGatewayV2, UpdateApi): RouteSelectionExpression targets SelectionExpression with no pattern constraint, and UpdateApi declares BadRequestException with httpError 400 — the variable rule itself is recorded behavior only.
  Emulator: the call succeeds. The replayed UpdateApi answered with the full API representation carrying 'RouteSelectionExpression': '$request.body' (and HTTP 201 — see the note below), so the refusal never happens and the previously stored '$request.body.action' is overwritten.
  Why: a client that makes a bad edit to a live WebSocket API is told the edit worked. The API is left holding a selection expression AWS cannot represent, so route selection for every subsequent frame on that API is undefined — exactly the strand this guard exists to prevent — and code that relies on a refused edit leaving the old routing in force is never exercised.
  Fix: the UpdateApi handler's RouteSelectionExpression validation (shared with CreateApi) in the apigatewayv2 service crate — reject a WEBSOCKET selection expression whose variable is not a field selector, and leave the stored expression untouched on refusal.
  Traces: apigatewayv2__lambda__logs.update-websocket-api-rejects-an-unexpected-selection-variable-and-keeps-the-old-expression.

Related, NOT re-filed here: the open issue 20261217T015435Z-apigatewayv2-8-net-new-causes-six-control-plane.md covers CreateApi accepting a custom RouteSelectionExpression on an HTTP API (its Cause 3) and UpdateApi answering HTTP 201 instead of the modelled 200 (its Cause 2). Neither covers the WEBSOCKET "unexpected variable" validation above, which is why it is filed separately; the 201 status this replay also shows is left to that issue.

## Evidence
Check apigatewayv2__lambda__logs.update-websocket-api-rejects-an-unexpected-selection-variable-and-keeps-the-old-expression:

Expected (real AWS): update_api(ApiId=<ws api>, RouteSelectionExpression="$request.body") raises ClientError ('BadRequestException', 'Unexpected variable in selection expression: $request.body') with HTTP 400, and GetApi still reads RouteSelectionExpression == '$request.body.action'.

Actual (emulator): the call returned successfully —
  AssertionError: real AWS refuses this call, but it succeeded and returned {'ResponseMetadata': {'HTTPStatusCode': 201, ...}, 'ApiId': '<id>', 'ProtocolType': 'WEBSOCKET', 'RouteSelectionExpression': '$request.body', 'ApiKeySelectionExpression': '$request.header.x-api-key', ...}
so no error code or message was produced at all and the stored expression was replaced. (The 'HTTPStatusCode': 201 on UpdateApi — the model binds PATCH /v2/apis/{ApiId} to code 200 — is already filed as Cause 2 of 20261217T015435Z-apigatewayv2-8-net-new-causes-six-control-plane.md.)

The positive control in the same check passes: UpdateApi(Description=...) is accepted and GetApi reads back both the new description and the untouched '$request.body.action'.

## Steps to Reproduce
1. CreateApi(Name=<unique>, ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action').
2. UpdateApi(ApiId=<api>, Description='agent message gateway') -> accepted; GetApi reads Description back and RouteSelectionExpression still '$request.body.action' (control, passes today).
3. UpdateApi(ApiId=<api>, RouteSelectionExpression='$request.body') -> AWS refuses HTTP 400 BadRequestException 'Unexpected variable in selection expression: $request.body'; the emulator accepts it and returns the API.
4. GetApi(ApiId=<api>) -> must still read '$request.body.action'; the emulator reads '$request.body'.
5. UpdateApi(ApiId=<api>, RouteSelectionExpression='$request.body.type') -> accepted; GetApi reads '$request.body.type'.
