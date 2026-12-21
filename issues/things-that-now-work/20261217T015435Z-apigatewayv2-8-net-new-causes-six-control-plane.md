Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.quick-create-route-key-update-rejected apigatewayv2.update-api-without-route-key-keeps-quick-create-route apigatewayv2.http-api-custom-route-selection-expression-rejected apigatewayv2.import-swagger-2-definition-rejected-openapi-3-imports-http-api apigatewayv2.stage-variable-update-past-512-characters-refused-function-keeps-the-stored-value apigatewayv2.websocket-lambda-proxy-payload-format-2-0-rejected apigatewayv2.websocket-request-models-without-selection-expression-rejected apigatewayv2.update-api-target-rewrites-quick-create-integration-uri-and-type apigatewayv2.update-api-target-sets-quick-create-integration-type
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.quick-create-route-key-update-rejected|_refusal#13|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {answer!r}")
Issue-Key: apigatewayv2.update-api-without-route-key-keeps-quick-create-route|_refusal#16|AssertionError|raise AssertionError(f"the update was expected to be refused but returned {answered!r}")
Issue-Key: apigatewayv2.http-api-custom-route-selection-expression-rejected|_refusal#4|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: apigatewayv2.import-swagger-2-definition-rejected-openapi-3-imports-http-api|run#6|AssertionError|raise AssertionError(
Issue-Key: apigatewayv2.stage-variable-update-past-512-characters-refused-function-keeps-the-stored-value|_error#17|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: apigatewayv2.websocket-lambda-proxy-payload-format-2-0-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: apigatewayv2.websocket-request-models-without-selection-expression-rejected|_refusal#9|AssertionError|raise AssertionError(f"the call was expected to be refused but returned {result!r}")
Issue-Key: apigatewayv2.update-api-target-rewrites-quick-create-integration-uri-and-type|run#18|AssertionError|assert shape == ("AWS_PROXY", "POST", "2.0"), f"a Lambda Target produced {shape!r}"
Issue-Key: apigatewayv2.update-api-target-sets-quick-create-integration-type|run#13|AssertionError|assert (to_fn["IntegrationMethod"], to_fn["PayloadFormatVersion"]) == ("POST", "2.0"), (
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 5c8463bb73772a0aec29148ce0bf3934685d04d6

# apigatewayv2: 8 net-new causes — six control-plane validations missing (quick-create RouteKey, HTTP RouteSelectionExpression, Swagger 2.0 import, 512-char stage variables, WebSocket PayloadFormatVersion 2.0, WebSocket RequestModels), a quick-create Lambda Target wired with IntegrationMethod ANY, and UpdateApi answering HTTP 201

> _Note: this issue was identified against the code base at commit `5c8463bb73772a0aec29148ce0bf3934685d04d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateApi

## Description
Eight distinct root causes where the emulator ACCEPTS or MIS-WIRES input that AWS refuses or shapes differently. Each stores state AWS would never hold, so every later read of the API is wrong too.

Cause 1 of 8: UpdateApi accepts a new RouteKey on a quick-created API.
  AWS: a RouteKey on an API created via quick create may not be modified — UpdateApi is refused 400 BadRequestException "The RouteKey cannot be modified for an API created via quick create" (fixed text, no variable parts), and the synthesized route is left exactly as created. Smithy: UpdateApi accepts RouteKey (SelectionKey) and declares BadRequestException httpError 400; the quick-create rule is recorded behavior.
  Emulator: the call succeeds and returns the API representation.
  Why: a caller believes it re-keyed the route; the route table silently no longer matches what the API reports.
  Fix: the UpdateApi handler's quick-create validation in the apigatewayv2 service crate.
  Traces: apigatewayv2.quick-create-route-key-update-rejected, apigatewayv2.update-api-without-route-key-keeps-quick-create-route.

Cause 2 of 8: UpdateApi answers HTTP 201 instead of 200.
  AWS: Smithy binds UpdateApi to PATCH /v2/apis/{ApiId} with http code 200. CreateApi is the 201.
  Emulator: the UpdateApi responses observed in the two quick-create checks carry ResponseMetadata HTTPStatusCode 201.
  Why: clients and proxies that branch on 201-means-created (and recorded-fixture comparisons) see a create where AWS reports an update.
  Fix: the UpdateApi handler's response serializer in the apigatewayv2 service crate — the modelled success code is 200.
  Traces: apigatewayv2.quick-create-route-key-update-rejected, apigatewayv2.update-api-without-route-key-keeps-quick-create-route.

Cause 3 of 8: CreateApi accepts a custom RouteSelectionExpression on an HTTP API.
  AWS: an HTTP API's route selection expression is fixed; CreateApi(ProtocolType='HTTP', RouteSelectionExpression=<anything else>) is refused 400 BadRequestException 'Route selection expression is currently limited to "${request.method} ${request.path}"' (fixed text), and GetApi on an accepted HTTP API always reads back '$request.method $request.path'. Recorded behavior; the model constrains the member only as a SelectionExpression.
  Emulator: CreateApi(ProtocolType='HTTP', RouteSelectionExpression='$request.body.action') succeeds and GetApi reads back the caller's expression.
  Why: the API is stored in a state AWS cannot represent, and route selection for every later request is undefined.
  Fix: the CreateApi handler's validation in the apigatewayv2 service crate.
  Traces: apigatewayv2.http-api-custom-route-selection-expression-rejected.

Cause 4 of 8: ImportApi accepts a Swagger 2.0 definition.
  AWS: ImportApi takes OpenAPI 3.0 only; a body whose version key is Swagger 2.0 is refused 400 BadRequestException "Unable to build importer with provided input. Unable to determine OAS version" (fixed text) and no API is created. Smithy: ImportApi declares BadRequestException httpError 400.
  Emulator: the Swagger 2.0 body is imported as an HTTP API and the API is left behind in GetApis.
  Why: an import that AWS rejects outright appears to have worked, so a caller ships a definition the real service will refuse.
  Fix: the ImportApi handler's body/OAS-version validation in the apigatewayv2 service crate.
  Traces: apigatewayv2.import-swagger-2-definition-rejected-openapi-3-imports-http-api.

Cause 5 of 8: UpdateStage accepts a stage variable value longer than 512 characters.
  AWS: a stage variable value is capped at 512 characters; a 513-character value is refused 400 BadRequestException with the message "The stage variable value '<value>' is too long.  The maximum length is 512." — fixed text with two spaces before "The maximum", where <value> is the rejected value copied from the request — and the stage keeps its stored variables. Recorded behavior (the model types StageVariables as a plain string map).
  Emulator: UpdateStage answers 200 and stores the over-long value, which GetStage then reads back.
  Why: a value the real service would reject is served to integrations, so size-limit handling is never exercised and the stored state is unreachable on AWS.
  Fix: the UpdateStage/CreateStage handler's StageVariables validation in the apigatewayv2 service crate.
  Traces: apigatewayv2.stage-variable-update-past-512-characters-refused-function-keeps-the-stored-value.

Cause 6 of 8: CreateIntegration on a WEBSOCKET API accepts PayloadFormatVersion 2.0.
  AWS: payload format 2.0 exists only for HTTP APIs; an AWS_PROXY integration on a WEBSOCKET API with PayloadFormatVersion='2.0' is refused HTTP 400 BadRequestException "Unsupported PayloadFormatVersion: 2.0" (fixed text plus the rejected version from the request) and nothing is stored; the identical request with '1.0' is accepted.
  Emulator: the 2.0 integration is created and read back with PayloadFormatVersion '2.0'.
  Why: a WebSocket integration is stored in a shape AWS cannot hold, so the event envelope the backend would receive is undefined.
  Fix: the CreateIntegration handler's protocol/PayloadFormatVersion validation in the apigatewayv2 service crate.
  Traces: apigatewayv2.websocket-lambda-proxy-payload-format-2-0-rejected.

Cause 7 of 8: CreateRoute on a WEBSOCKET API accepts RequestModels with no ModelSelectionExpression.
  AWS: refused 400 BadRequestException "A model selection expression is empty, yet request models were provided. Please nullify both or provide at least a model selection expression" (fixed text) and no route is left behind; the same request with ModelSelectionExpression is accepted.
  Emulator: CreateRoute answers 201 and stores the route with RequestModels {'$default': '<model>'} and no selection expression.
  Why: the route can never validate a body (there is no expression to select a model with), yet the control plane reports it as configured.
  Fix: the CreateRoute/UpdateRoute handler's RequestModels/ModelSelectionExpression cross-validation in the apigatewayv2 service crate.
  Traces: apigatewayv2.websocket-request-models-without-selection-expression-rejected.

Cause 8 of 8: a quick-create Lambda Target produces IntegrationMethod 'ANY' instead of 'POST'.
  AWS: when CreateApi/UpdateApi Target names a Lambda function, API Gateway synthesizes an AWS_PROXY integration whose IntegrationMethod is POST (Lambda is always invoked with POST) and PayloadFormatVersion 2.0.
  Emulator: GetIntegration reads back ('AWS_PROXY', 'ANY', '2.0') — the integration method is ANY.
  Why: a client reading the synthesized integration (or exporting/re-importing it) sees a method Lambda proxy integrations never have, and any consumer that re-creates the integration from that read produces an invalid one.
  Fix: the quick-create integration synthesis shared by the CreateApi and UpdateApi handlers in the apigatewayv2 service crate.
  Traces: apigatewayv2.update-api-target-rewrites-quick-create-integration-uri-and-type, apigatewayv2.update-api-target-sets-quick-create-integration-type.

## Evidence
Cause 1: UpdateApi(ApiId=<quick-created api>, RouteKey='POST /orders') expected ('BadRequestException', 'The RouteKey cannot be modified for an API created via quick create'); the emulator returned the API (AssertionError: the call was expected to be refused but returned {... 'ProtocolType': 'HTTP', 'RouteSelectionExpression': '$request.method $request.path' ...}).
Cause 2: the same UpdateApi responses carry 'ResponseMetadata': {'HTTPStatusCode': 201, ...}; Smithy binds UpdateApi to PATCH /v2/apis/{ApiId} with code 200.
Cause 3: CreateApi(ProtocolType='HTTP', RouteSelectionExpression='$request.body.action') expected a refusal 'Route selection expression is currently limited to "${request.method} ${request.path}"'; the emulator answered with the API, reading back 'RouteSelectionExpression': '$request.body.action'.
Cause 4: ImportApi(Body=<Swagger 2.0 JSON>) expected ('BadRequestException', 'Unable to build importer with provided input. Unable to determine OAS version'); the emulator imported it (AssertionError: a Swagger 2.0 definition imported as protocol 'HTTP').
Cause 5: UpdateStage(StageVariables={<name>: <513-character value>}) expected BadRequestException "The stage variable value '<value>' is too long.  The maximum length is 512."; the emulator answered 200 and GetStage read the 513-character value back.
Cause 6: CreateIntegration(ApiId=<websocket api>, IntegrationType='AWS_PROXY', IntegrationUri=<lambda invoke arn>, PayloadFormatVersion='2.0') expected ('BadRequestException', 400, 'Unsupported PayloadFormatVersion: 2.0'); the emulator created it and returned PayloadFormatVersion '2.0'.
Cause 7: CreateRoute(ApiId=<websocket api>, RouteKey='order', RequestModels={'$default': 'OrderBody'}, RouteResponseSelectionExpression='$default') expected ('BadRequestException', 'A model selection expression is empty, yet request models were provided. Please nullify both or provide at least a model selection expression'); the emulator answered 201 with that route.
Cause 8: after UpdateApi(Target=<lambda function>), GetIntegration returned ('AWS_PROXY', 'ANY', '2.0'); AWS returns ('AWS_PROXY', 'POST', '2.0') ("function target method/payload: 'ANY', '2.0'").

## Steps to Reproduce
1. CreateApi(ProtocolType='HTTP', RouteKey='GET /orders', Target='https://example.com/orders'); UpdateApi(ApiId=<api>, RouteKey='POST /orders') -> AWS refuses; the emulator accepts and answers HTTP 201.
2. CreateApi(ProtocolType='HTTP', RouteSelectionExpression='$request.body.action') -> AWS refuses.
3. ImportApi(Body=json with 'swagger': '2.0') -> AWS refuses; then the same paths as an OpenAPI 3.0 body import fine.
4. CreateStage(StageVariables={v: <512 chars>}); UpdateStage(StageVariables={v: <513 chars>}) -> AWS refuses and keeps the stored value.
5. CreateApi(ProtocolType='WEBSOCKET', RouteSelectionExpression='$request.body.action'); CreateIntegration(IntegrationType='AWS_PROXY', IntegrationUri=<lambda invoke arn>, PayloadFormatVersion='2.0') -> AWS refuses; '1.0' is accepted.
6. On the same WebSocket API: CreateModel(...); CreateRoute(RouteKey='order', Target='integrations/<id>', RequestModels={'$default': 'OrderBody'}) with no ModelSelectionExpression -> AWS refuses.
7. CreateApi(ProtocolType='HTTP', Target='https://example.com/x'); UpdateApi(Target=<lambda function arn>); GetIntegration -> IntegrationMethod must be POST.
