Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-create-http-api-over-model-length-name-description-version-and-cors-values
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-create-http-api-over-model-length-name-description-version-and-cors-values apigatewayv2-websocket-header-and-method-route-selection-stage-description-and-passthrough apigatewayv2-http-stage-variable-hyphen-name-refused-space-in-value-stored
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateApi|2xx->4xx|$.apiEndpoint
Issue-Key: apigateway|CreateApi|2xx->4xx|$.apiId
Issue-Key: apigateway|CreateApi|2xx->4xx|$.apiKeySelectionExpression
Issue-Key: apigateway|CreateApi|2xx->4xx|$.createdDate
Issue-Key: apigateway|CreateApi|2xx->4xx|$.disableExecuteApiEndpoint
Issue-Key: apigateway|CreateApi|2xx->4xx|$.ipAddressType
Issue-Key: apigateway|CreateApi|2xx->4xx|$.name
Issue-Key: apigateway|CreateApi|2xx->4xx|$.protocolType
Issue-Key: apigateway|CreateApi|2xx->4xx|$.routeSelectionExpression
Issue-Key: apigateway|CreateApi|2xx->4xx|$.tags
Issue-Key: apigateway|CreateApi|2xx->4xx|status
Issue-Key: apigateway|CreateApi|2xx->4xx|$.description
Issue-Key: apigateway|CreateApi|2xx->4xx|$.version
Issue-Key: apigateway|CreateApi|2xx->4xx|$.corsConfiguration
Issue-Key: apigateway|CreateStage|2xx->4xx|$.createdDate
Issue-Key: apigateway|CreateStage|2xx->4xx|$.defaultRouteSettings
Issue-Key: apigateway|CreateStage|2xx->4xx|$.lastUpdatedDate
Issue-Key: apigateway|CreateStage|2xx->4xx|$.routeSettings
Issue-Key: apigateway|CreateStage|2xx->4xx|$.stageName
Issue-Key: apigateway|CreateStage|2xx->4xx|$.stageVariables
Issue-Key: apigateway|CreateStage|2xx->4xx|$.tags
Issue-Key: apigateway|CreateStage|2xx->4xx|status
Issue-Key: apigateway|GetStage|2xx->4xx|$.createdDate
Issue-Key: apigateway|GetStage|2xx->4xx|$.defaultRouteSettings
Issue-Key: apigateway|GetStage|2xx->4xx|$.lastUpdatedDate
Issue-Key: apigateway|GetStage|2xx->4xx|$.routeSettings
Issue-Key: apigateway|GetStage|2xx->4xx|$.stageName
Issue-Key: apigateway|GetStage|2xx->4xx|$.stageVariables
Issue-Key: apigateway|GetStage|2xx->4xx|$.tags
Issue-Key: apigateway|GetStage|2xx->4xx|status
Issue-Key: apigateway|CreateStage|2xx->4xx|$.description
Issue-Key: apigateway|CreateIntegration|2xx->4xx|$.connectionType
Issue-Key: apigateway|CreateIntegration|2xx->4xx|$.integrationId
Issue-Key: apigateway|CreateIntegration|2xx->4xx|$.integrationMethod
Issue-Key: apigateway|CreateIntegration|2xx->4xx|$.integrationType
Issue-Key: apigateway|CreateIntegration|2xx->4xx|$.integrationUri
Issue-Key: apigateway|CreateIntegration|2xx->4xx|$.payloadFormatVersion
Issue-Key: apigateway|CreateIntegration|2xx->4xx|$.timeoutInMillis
Issue-Key: apigateway|CreateIntegration|2xx->4xx|status
Issue-Key: apigateway|GetStage|2xx->4xx|$.description
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: cfa1fbcd4a08f417dd8f60cc3b0897aad458f307

# apigateway CreateApi, CreateStage and CreateIntegration refuse valid requests within modeled bounds (9 causes)

> _Note: this issue was identified against the code base at commit `cfa1fbcd4a08f417dd8f60cc3b0897aad458f307`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApi

## Description
The ApiGatewayV2 create handlers refuse requests that sit inside the bounds the Smithy model states, so legitimate resources are never created. Nine causes, all on the same over-strict input validation.

Cause 1 of 9: CreateApi with a Name at the modeled maximum length.
AWS: Smithy CreateApi.Name targets StringWithLengthBetween1And128 (@length min 1, max 128); a name of exactly 128 characters is valid and CreateApi answers 201 with apiId, name, protocolType HTTP, ipAddressType ipv4, routeSelectionExpression, apiKeySelectionExpression, apiEndpoint, createdDate, tags and disableExecuteApiEndpoint false.
Emulator: answers 400 and no body member at all is produced.
Why: a client that names an API at the documented limit cannot create it; every downstream call in the client's workflow fails against an API id that was never issued.
Fix: CreateApi's input validation (the name length bound) in the apigatewayv2 operation handler.
Traces: apigatewayv2-create-http-api-over-model-length-name-description-version-and-cors-values#task#1.

Cause 2 of 9: CreateApi with a Description at the modeled maximum length.
AWS: Smithy CreateApi.Description targets StringWithLengthBetween0And1024; a 1024-character description is valid and the call answers 201, echoing description verbatim.
Emulator: answers 400.
Why: documented-length descriptions are unusable.
Fix: CreateApi input validation (description length bound).
Traces: apigatewayv2-create-http-api-over-model-length-name-description-version-and-cors-values#task#2.

Cause 3 of 9: CreateApi with a Version at the modeled maximum length.
AWS: Smithy CreateApi.Version targets StringWithLengthBetween1And64; a 64-character version is valid and the call answers 201 echoing version.
Emulator: answers 400.
Why: same — a valid version string is refused.
Fix: CreateApi input validation (version length bound).
Traces: apigatewayv2-create-http-api-over-model-length-name-description-version-and-cors-values#task#3.

Cause 4 of 9: CreateApi with a corsConfiguration whose values sit at the low end of the permitted range.
AWS: Smithy CreateApi.CorsConfiguration targets Cors; recorded behavior shows the API created (201) with corsConfiguration echoed as {allowMethods: [GET]}.
Emulator: answers 400 and creates nothing.
Why: an HTTP API cannot be created with a minimal CORS configuration.
Fix: CreateApi CORS validation.
Traces: apigatewayv2-create-http-api-over-model-length-name-description-version-and-cors-values#task#4.

Cause 5 of 9: CreateStage refuses a stage variable value that contains a space.
AWS: Smithy StageVariablesMap value targets StringWithLengthBetween0And2048 and places no character restriction on the value (only variable NAMES are restricted to word characters); recorded behavior shows CreateStage answering 201 with stageVariables {backend_host: 'example.com /v1'}.
Emulator: answers 400, so the stage is never created.
Why: stage variable values holding spaces (paths, descriptions, composite values) cannot be set at all.
Fix: CreateStage's stageVariables validation — the character rule must apply to the variable name, not its value.
Traces: apigatewayv2-http-stage-variable-hyphen-name-refused-space-in-value-stored#task#6.

Cause 6 of 9: GetStage cannot read back the stage cause 5 refused.
AWS: 200 with stageName, defaultRouteSettings, routeSettings, stageVariables, createdDate, lastUpdatedDate and tags.
Emulator: 404 — a direct consequence of the refused create, listed separately because it is its own replay step.
Fix: resolved by cause 5; same handler/state.
Traces: apigatewayv2-http-stage-variable-hyphen-name-refused-space-in-value-stored#task#7.

Cause 7 of 9: CreateStage on a WEBSOCKET API refuses a Description at the modeled maximum length.
AWS: Smithy CreateStage.Description targets StringWithLengthBetween0And1024; a 1024-character description is valid and the call answers 201 echoing stageName, description, defaultRouteSettings, routeSettings, stageVariables, createdDate, lastUpdatedDate and tags.
Emulator: answers 400.
Fix: CreateStage input validation (description length bound).
Traces: apigatewayv2-websocket-header-and-method-route-selection-stage-description-and-passthrough#task#4.

Cause 8 of 9: CreateIntegration on a WEBSOCKET API refuses a valid HTTP_PROXY integration.
AWS: Smithy CreateIntegration accepts IntegrationType HTTP_PROXY with IntegrationMethod, IntegrationUri and ConnectionType INTERNET; the call answers 201 with integrationId, integrationType HTTP_PROXY, integrationMethod GET, integrationUri, connectionType INTERNET, timeoutInMillis 30000 (within the modeled 50..30000 range) and payloadFormatVersion 1.0.
Emulator: answers 400 and creates no integration.
Why: WebSocket routes cannot be wired to an HTTP backend.
Fix: CreateIntegration input validation for the WEBSOCKET protocol type.
Traces: apigatewayv2-websocket-header-and-method-route-selection-stage-description-and-passthrough#task#5.

Cause 9 of 9: GetStage cannot read back the WEBSOCKET stage cause 7 refused.
AWS: 200 with the stage members above.
Emulator: 404.
Fix: resolved by cause 7.
Traces: apigatewayv2-websocket-header-and-method-route-selection-stage-description-and-passthrough#task#8.

## Evidence
Cause 1: expected status 201 with $.name = the 128-character name, $.protocolType 'HTTP', $.ipAddressType 'ipv4', $.routeSelectionExpression '$request.method $request.path', $.apiKeySelectionExpression '$request.header.x-api-key', $.tags {'sim2real': 'agw2-wire'}, $.disableExecuteApiEndpoint false; got status 400 with every one of those members missing. The same cluster covers apigatewayv2-websocket-header-and-method-route-selection-stage-description-and-passthrough#task#2 and #task#3.
Cause 2: expected 201 with $.description = the 1024-character string; got 400.
Cause 3: expected 201 with $.version = the 64-character string; got 400.
Cause 4: expected 201 with $.corsConfiguration {'allowMethods': ['GET']}; got 400. Cluster also covers task#5 and task#6 of the same fixture.
Cause 5: expected 201 with $.stageVariables {'backend_host': 'example.com /v1'}; got 400.
Cause 6: expected 200 for GetStage on 'sim2real-probe-sp-30b70a86'; got 404.
Cause 7: expected 201 with $.description = the 1024-character string and $.stageVariables {'a': 'b c'}; got 400.
Cause 8: expected 201 with $.integrationType 'HTTP_PROXY', $.integrationMethod 'GET', $.integrationUri 'https://example.com', $.connectionType 'INTERNET', $.timeoutInMillis 30000, $.payloadFormatVersion '1.0'; got 400.
Cause 9: expected 200 for GetStage; got 404.

## Steps to Reproduce
1. Replay fixture apigatewayv2-create-http-api-over-model-length-name-description-version-and-cors-values, steps task#1 (name at 128 chars), task#2 (description at 1024 chars), task#3 (version at 64 chars) and task#4 (minimal corsConfiguration): each CreateApi answers 400 instead of 201.
2. Replay fixture apigatewayv2-http-stage-variable-hyphen-name-refused-space-in-value-stored, task#6 (CreateStage with stageVariables {backend_host: 'example.com /v1'}) then task#7 (GetStage): 400 then 404 instead of 201 then 200.
3. Replay fixture apigatewayv2-websocket-header-and-method-route-selection-stage-description-and-passthrough, task#4 (CreateStage with 1024-char description), task#5 (CreateIntegration HTTP_PROXY) and task#8 (GetStage): 400, 400 and 404 instead of 201, 201 and 200.
