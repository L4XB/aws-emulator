Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix
Issue-Key: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix|_https_get#25|PublishedUrlRejected|url = urlsplit(ctx.endpoint_url(gateway_host))
Issue-Commit: 705d5fe561c2f06521cffa74ee4daa096a6ecf9b

# acm__apigatewayv2: the custom domain's published ApiGatewayDomainName is not a host the emulator serves, so a multi-level API mapping key can never be exercised (prefix stripping and the 403 on an unmapped path)

> _Note: this issue was identified against the code base at commit `705d5fe561c2f06521cffa74ee4daa096a6ecf9b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
Cause 1 of 1: GetDomainName publishes DomainNameConfigurations[0].ApiGatewayDomainName in the right FORM for an AVAILABLE REGIONAL custom domain, but that name is not registered among the emulator's own serving hosts, so no client can be given an address to dial it and the custom-domain data plane is never reached. Every control-plane call before it succeeds (ACM ImportCertificate, CreateDomainName, CreateApiMapping with a two-segment key, GetDomainName reaching DomainNameStatus AVAILABLE).
Failing check ids: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix
Related, and NOT carrying this check's replay key: open 20261208T203536Z-acm-apigatewayv2-the-regional-custom-domain-s-published.md and 20261209T020246Z-apigatewayv2-getdomainname-publishes-apigatewaydomainname-as-an-unserved-localhost.md describe the same publication seam for other checks; this check is a third consumer of it and is covered by neither.

AWS: Smithy (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json): CreateDomainName POST /v2/domainnames -> 201 and GetDomainName GET /v2/domainnames/{DomainName} -> 200 both return DomainNameConfigurations, whose ApiGatewayDomainName (jsonName apiGatewayDomainName) is the host a customer points DNS at; CreateApiMapping POST /v2/domainnames/{DomainName}/apimappings -> 201 with apiId/stage/apiMappingKey (SelectionKey). The data plane is recorded behavior only (docs.aws.amazon.com/apigateway/latest/developerguide/http-api-mappings.html): ApiGatewayDomainName must be a resolvable, portless DNS host the service ANSWERS TLS on for the custom name. Dialled with SNI/Host set to the custom domain, API Gateway resolves (Host, leading path segments) through the domain's API mappings; for a multi-level mapping key such as 'orders/v1' it strips that prefix before route selection, so GET /orders/v1/items/7 reaches route 'GET /items/{id}' with payload-2.0 rawPath '/items/7', requestContext.http.path '/items/7', pathParameters {'id':'7'} and requestContext.domainName = the custom domain; and a path matching no mapping ('/orders/items/7', '/orders') is answered 403 with body exactly {"message":"Forbidden"} — not the 404 a route miss gives. On AWS the published host has the shape d-<id>.execute-api.<region>.amazonaws.com; the labels, address and port are per-environment, so the requirement is only that the published name be a host the emulator answers on.
Emulator: ApiGatewayDomainName is published as a portless d-<id>.execute-api.<region>.localhost name (recorded this run as d-22ftwv00cl.execute-api.us-west-2.localhost; the id label and .localhost suffix are per-run/per-environment values) and DomainNameStatus reaches AVAILABLE, but the name is not one of the emulator's own hosts, so its own published-target gate refuses to resolve it and no request is ever issued. Verbatim: 'simparity.published.PublishedUrlRejected: endpoint_url was given https://d-22ftwv00cl.execute-api.us-west-2.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener'. Because the connection is never made, the emulator produces no HTTP status, no error code and no body at the custom-domain data plane at all.
Why: ApiGatewayDomainName exists to be connected to — it is the one value AWS hands a caller to wire a custom domain up. A client ported from AWS resolves and dials it with its own name as SNI/Host; against this emulator that address cannot be obtained, so multi-level mapping-key prefix stripping, the payload-2.0 rawPath/pathParameters contract through a mapping, and the 403 {"message":"Forbidden"} for an unmapped path are all unreachable — and only after every control-plane call reported success.
Fix: the apigatewayv2 CreateDomainName/UpdateDomainName/GetDomainName handlers' publication of DomainNameConfigurations[].ApiGatewayDomainName plus the per-resource listener registration that must make the announced name one of the emulator's own hosts; then the custom-domain front door that terminates TLS for the custom name and resolves Host + leading path segments through the domain's API mappings (stripping a multi-segment key before route selection, 403 when no mapping matches).
Traces: acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix (mismatch).

## Evidence
Cause 1 — Expected (AWS): with an HTTP API whose route 'GET /items/{id}' is a payload-2.0 Lambda proxy on $default, a REGIONAL custom domain holding the imported certificate, and CreateApiMapping(ApiMappingKey='orders/v1', Stage='$default'), a GET https://<ApiGatewayDomainName>/orders/v1/items/7 with SNI/Host = <custom domain> answers 200 with body {"rawPath":"/items/7","routeKey":"GET /items/{id}","httpPath":"/items/7","domainName":"<custom domain>","pathParameters":{"id":"7"}}, and GET /orders/items/7 and GET /orders both answer (403, '{"message":"Forbidden"}').
Actual (emulator): no request is issued at all —
  File "context.py", line 708, in endpoint_route
    return self._published_target(url, "endpoint_url"), {}
  File "context.py", line 724, in _published_target
    raise PublishedUrlRejected(...)
  simparity.published.PublishedUrlRejected: endpoint_url was given https://d-22ftwv00cl.execute-api.us-west-2.localhost (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:36391/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
Verdict: mismatch. 'd-22ftwv00cl', the '.localhost' suffix, '127.0.0.1' and 36391 are per-run environment values; the divergence is that the published regional endpoint host of a REGIONAL custom domain is not a host the emulator serves.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the behavioral suite (service heading: acm__apigatewayv2).
2. lambda: create an echo function returning the payload-2.0 fields rawPath/routeKey/requestContext.http.path/requestContext.domainName/pathParameters; apigatewayv2: create an HTTP API with route 'GET /items/{id}' (AWS_PROXY, PayloadFormatVersion 2.0) on the auto-deployed $default stage.
3. acm: ImportCertificate a self-signed leaf for <domain>.
4. apigatewayv2: CreateDomainName(DomainName=<domain>, DomainNameConfigurations=[{CertificateArn:<arn>, EndpointType:'REGIONAL', SecurityPolicy:'TLS_1_2'}]) and CreateApiMapping(DomainName=<domain>, ApiId=<api>, Stage='$default', ApiMappingKey='orders/v1').
5. Poll GetDomainName until DomainNameConfigurations[0].DomainNameStatus == 'AVAILABLE' and read ApiGatewayDomainName — observe a portless d-<id>.execute-api.<region>.localhost name.
6. Ask the emulator for an address for that published host (ctx.endpoint_url(<host>)). Observe the refusal: the published host is not one of the emulator's own hosts, so the custom domain cannot be dialled. On AWS that host accepts the TLS connection for <domain>.
7. Once the published name is a served host, verify GET /orders/v1/items/7 (SNI/Host=<domain>) is 200 with the key stripped from rawPath/httpPath and requestContext.domainName = <domain>, and that /orders/items/7 and /orders answer 403 {"message":"Forbidden"}.
8. Re-replay acm__apigatewayv2.http-api-multilevel-api-mapping-key-strips-prefix.
