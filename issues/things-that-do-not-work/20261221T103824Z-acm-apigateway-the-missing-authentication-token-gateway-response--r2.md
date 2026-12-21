Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime
Issue-Key: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime|run#29|AssertionError|assert got == want, f"an unmapped path on the custom domain answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.acm#CertificateManager com.amazonaws.apigateway#BackplaneControlService
Issue-Commit: e8d6579992dde5289c8aa6e699342c3c6dd0e611

# acm__apigateway: the MISSING_AUTHENTICATION_TOKEN gateway-response body served on a REST custom domain omits its terminating newline

> _Note: this issue was identified against the code base at commit `e8d6579992dde5289c8aa6e699342c3c6dd0e611`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateBasePathMapping

## Description
One net-new root cause, grounded in the single failing check of this service heading that the replay report does not mark ALREADY FILED or OWNED.

Cause 1 of 1: a request arriving on a REGIONAL REST custom domain on a path that no base-path mapping and no resource/method matches is refused 403 with the MISSING_AUTHENTICATION_TOKEN gateway response, but the emulator serves that response body WITHOUT its terminating line feed.

AWS: recorded behavior only for the byte-level body. The Smithy model defines the gateway-response surface but not its default bytes — com.amazonaws.apigateway#GatewayResponseType is an enum whose values include MISSING_AUTHENTICATION_TOKEN, and PutGatewayResponse/GetGatewayResponse let a customer override statusCode and responseTemplates for that type; nothing in the model states the default body. The recording shows that a GET of an unmapped base path on a custom domain (here `/v3/x`, where the empty base path is mapped to an API that has no such resource) is answered with HTTP 403, header `x-amzn-ErrorType: MissingAuthenticationTokenException`, and body `{"message":"Missing Authentication Token"}` terminated by a single LF (0x0A). The JSON object is entirely FIXED text for this error class — there is no variable part interpolated from the request or from state; the only request-derived facts in the answer are the 403 status and the ErrorType header, both of which the emulator already gets right.

Emulator: the same request is answered 403 with the same `x-amzn-ErrorType: MissingAuthenticationTokenException` header but the body `{"message":"Missing Authentication Token"}` with the trailing LF absent, i.e. the body is one byte short of AWS's.

Why: a client that compares the gateway-response body byte-for-byte, hashes it, checks Content-Length, or reads $context.responseLength for the refusal computes a value one byte below AWS's, so any contract test or fixture pinned to AWS's refusal body fails against the emulator even though status and error code are right. Because this is the body AWS emits for the whole default (non-customised) gateway-response family, the missing LF is visible on every pre-integration refusal served through a custom domain, not only on MISSING_AUTHENTICATION_TOKEN, and it makes the custom-domain front door disagree with the execute-api front door if only one of them is fixed.

Fix: the gateway-response serializer on the execute-api/custom-domain invoke path in the apigateway crate — the component that renders a default GatewayResponseType body must emit the JSON object followed by exactly one LF, and the Content-Length / responseLength it reports must count that byte. The same renderer must be used whether the request arrives on the published regional custom-domain host or on the execute-api host.

Note: open issue 20261219T194101Z-apigateway-3-causes-the-default-missing-authentication-token.md describes the same missing-LF symptom for the execute-api address under the `apigateway` service heading. It does not cover this check — the replay report does not mark this check OWNED by it or ALREADY FILED — so it is filed here for the custom-domain path; a fixer should make sure one shared serializer satisfies both.

Traces: acm__apigateway.rest-custom-domain-base-path-routing-at-runtime.

## Evidence
Cause 1 — check acm__apigateway.rest-custom-domain-base-path-routing-at-runtime:
  AssertionError: an unmapped path on the custom domain answered (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}'), expected (403, 'MissingAuthenticationTokenException', '{"message":"Missing Authentication Token"}\n')

  Expected (real AWS): status 403, header x-amzn-ErrorType = MissingAuthenticationTokenException, body '{"message":"Missing Authentication Token"}\n' (43 bytes: the 42-byte fixed JSON object plus one LF).
  Actual (emulator):   status 403, header x-amzn-ErrorType = MissingAuthenticationTokenException, body '{"message":"Missing Authentication Token"}' (42 bytes, no LF).
  Difference: the single terminating LF, and nothing else. The status and the ErrorType header match.
  Fixed vs variable: the whole message '{"message":"Missing Authentication Token"}' is fixed text for this refusal class; no name, id, value or limit from the request or from emulator state appears in it.

  Legs of the same check that DO pass, so they are not part of this defect: the empty base path routes to API A and `v2` routes to API B with $context.domainName/$context.domainPrefix resolved to the custom name, the execute-api address reports its own host, and GetBasePathMappings lists exactly the two mappings.

## Steps to Reproduce
1. ImportCertificate (ACM) a self-signed RSA certificate whose CN and SAN are a custom domain name <domain>.
2. apigateway CreateDomainName domainName=<domain> regionalCertificateArn=<arn> securityPolicy=TLS_1_2 endpointConfiguration={'types':['REGIONAL']}; poll GetDomainName until domainNameStatus == AVAILABLE and take regionalDomainName as the gateway host.
3. Create two REGIONAL REST APIs, each with a resource `x` whose GET is authorizationType=NONE over a MOCK integration (requestTemplates {'application/json':'{"statusCode": 200}'}) with a 200 method/integration response, and CreateDeployment stageName='live'.
4. CreateBasePathMapping(domainName=<domain>, restApiId=<A>, stage='live')  (empty base path) and CreateBasePathMapping(domainName=<domain>, basePath='v2', restApiId=<B>, stage='live').
5. Over TLS to the published gateway host with SNI and Host set to <domain>, GET /x -> 200 from API A, and GET /v2/x -> 200 from API B (both match today).
6. GET /v3/x on the same connection target: no mapping named `v3` exists, so it falls to the empty base path, where API A has no /v3 resource.
   AWS: 403, x-amzn-ErrorType: MissingAuthenticationTokenException, body '{"message":"Missing Authentication Token"}' followed by a single LF.
   Emulator: the same status and header, but the body has no trailing LF.
