Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudfront.viewer-host-header-forwarded-to-api-origin-rejected
Issue-Key: apigateway__cloudfront.viewer-host-header-forwarded-to-api-origin-rejected|run#29|AssertionError|assert refused.status_code == 403, (
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# A viewer Host header forwarded to an API Gateway origin is served 200 instead of API Gateway's 403 Forbidden

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDistribution

## Description
Cause 1 of 1: the execute-api data plane serves a request whose Host header names something other than the API's own endpoint.

AWS: a REST API stage is located by the request's Host header. When a CloudFront behaviour uses the AllViewer origin request policy, the viewer's Host (the distribution's domain name) is forwarded to the API Gateway origin, no API matches that host and the stage answers 403 with body {"message": "Forbidden"}; the twin behaviour behind AllViewerExceptHostHeader drops Host, CloudFront sends the origin's own host, and the same origin serves the integration body 200 (recorded behavior only — the routing rule is not in the Smithy model; the 403 Forbidden body is API Gateway's standard gateway response for a request that matches no API). The message text is fixed.

Emulator: the Host-forwarding behaviour is answered 200 with the integration's body ('{"hosted": "api"}') — the gateway ignores the Host header and routes by path/id alone.

Why: a client debugging a CloudFront-in-front-of-API-Gateway setup sees the misconfiguration work in the emulator and break in AWS; the negative class (forwarded Host is refused) cannot be exercised at all.

Fix: host-based API lookup in the execute-api request router — a Host that names no API or custom domain must produce the 403 Forbidden gateway response.

Traces: the failing check below.

## Evidence
Expected: GET <distribution>/viewer-host/x (behaviour with the AllViewer origin request policy) -> 403, body {"message": "Forbidden"}.
Actual: AssertionError: forwarding the viewer Host to the API answered 200, expected 403; body '{"hosted": "api"}'. The twin behaviour that drops Host correctly serves 200.

## Steps to Reproduce
1. Create a REGIONAL REST API with a MOCK {proxy+} GET that returns a fixed body and deploy it to a stage.
2. Create a distribution with that stage as a custom origin and two behaviours: /host-dropped/* with the AllViewerExceptHostHeader origin request policy and /viewer-host/* with AllViewer.
3. Once deployed, GET <distribution>/host-dropped/x (200, body served) and GET <distribution>/viewer-host/x.
4. Observe 200 with the integration body instead of 403 {"message": "Forbidden"}.
