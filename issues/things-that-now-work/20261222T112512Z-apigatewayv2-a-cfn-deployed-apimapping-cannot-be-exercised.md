Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2.deploy-api-mapping-cfn-behaves
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2.deploy-api-mapping-cfn-behaves|_invoke#21|PublishedUrlRejected|raw_sock = socket.create_connection(ctx.endpoint_host(gw_host, 443), timeout=10)
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: 0e6d4b3f273bfd7360a43e2673d8cba681695db0

# apigatewayv2: a CFN-deployed ApiMapping cannot be exercised — GetDomainName publishes ApiGatewayDomainName as a 'd-<id>.execute-api.<region>.localhost' host the emulator does not serve

> _Note: this issue was identified against the code base at commit `0e6d4b3f273bfd7360a43e2673d8cba681695db0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
Cause 1 of 1: the regional endpoint hostname a custom domain publishes in DomainNameConfigurations[].ApiGatewayDomainName is not an address the emulator answers on, so no client can reach an API through a custom-domain API mapping. Failing check: apigatewayv2.deploy-api-mapping-cfn-behaves.

AWS: Smithy: GetDomainName -> DomainName.DomainNameConfigurations[].ApiGatewayDomainName (__string, jsonName apiGatewayDomainName), documented as "A domain name for the API", alongside HostedZoneId ("The Amazon Route 53 Hosted Zone ID of the endpoint"). In AWS this member is the service-owned regional endpoint hostname that a customer CNAMEs/aliases their own domain at; it resolves and terminates TLS, and the domain-mapping lookup is keyed on the SNI/Host the client sends (the customer domain), not on the literal regional hostname. It is therefore a reachable host of the service. Recorded behavior: the check resolves ApiGatewayDomainName, connects to it on 443, speaks TLS with server_hostname = the custom domain, and sends Host: <custom domain>, expecting HTTP 200 with the upstream body.

Emulator: CreateDomainName/GetDomainName publish ApiGatewayDomainName as 'd-<id>.execute-api.<region>.localhost' (recorded example 'd-22ftwv00cl.execute-api.us-west-2.localhost'), which is not one of the emulator's own served hosts. The replay refuses the published target before any request is made: simparity.published.PublishedUrlRejected: "endpoint_host was given d-<id>.execute-api.<region>.localhost:443 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address". The control-plane half of the check (GetApiMapping reporting ApiId and Stage '$default' for the CloudFormation-created AWS::ApiGatewayV2::ApiMapping) therefore never gets a data-plane verdict.

Why: a client that follows AWS's own contract — read ApiGatewayDomainName, point DNS at it, then invoke the custom domain — cannot reach the API at all against the emulator. Every custom-domain scenario (API mappings, multi-level mapping keys, mTLS, routing rules) is unreachable, and the ApiMapping resource's actual routing effect is unobservable, because the only address the service publishes for the domain's dedicated endpoint is not served.

Fix: the DomainName state/serializer for apigatewayv2 must mint ApiGatewayDomainName as a host the emulator actually serves (its own endpoint host, a documented own host, or a loopback address for a loopback endpoint), and the execute-api front door must accept a connection on that host whose TLS SNI / Host header names the mapped custom domain and dispatch it through the domain's API mappings to the named stage. The same value must be published consistently by CreateDomainName, GetDomainName and GetDomainNames.

Note: the open issue 20261208T202905Z-acm-apigateway-apigatewayv2-cloudformati-...-getdomainname-publishes-apigatewaydomainname-as.md and 20261115T205932Z-apigatewayv2-a-custom-domain-s-apigatewaydomainname-is-announced.md describe the same published-host defect under other services/shapes; neither carries this check's replay key, so it is filed here for the apigatewayv2 heading.

Traces: apigatewayv2.deploy-api-mapping-cfn-behaves.

## Evidence
Expected: GetDomainName returns DomainNameConfigurations[0].ApiGatewayDomainName naming a host the emulator serves; connecting to that host on 443 with SNI/Host set to the mapped custom domain returns HTTP 200 and the upstream body served by the $default stage's HTTP_PROXY target; GetApiMapping(ApiMappingId, DomainName) returns the CFN-created mapping's ApiId and Stage '$default'.
Actual: ApiGatewayDomainName is published as 'd-<id>.execute-api.<region>.localhost' (e.g. 'd-22ftwv00cl.execute-api.us-west-2.localhost' — 'd-<id>' and the region are per-run/per-deployment values, the '.execute-api.<region>.localhost' suffix is the fixed, unserved shape). The replay refuses it: simparity.published.PublishedUrlRejected: endpoint_host was given d-<id>.execute-api.<region>.localhost:443 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs an own host[:port]: the endpoint host, a documented own host or, for a loopback endpoint, a loopback address. No HTTP status is ever observed because the connection target is not reachable.

## Steps to Reproduce
1. acm:ImportCertificate a self-signed cert for <domain>.example.com.
2. cloudformation:CreateStack with AWS::ApiGatewayV2::DomainName (REGIONAL, TLS_1_2, the imported CertificateArn), AWS::ApiGatewayV2::Api (HTTP, Target=<upstream URL>, RouteKey 'ANY /'), and AWS::ApiGatewayV2::ApiMapping (DomainName=<domain>, ApiId=!Ref api, Stage='$default'); wait for CREATE_COMPLETE.
3. apigatewayv2:GetApiMapping(ApiMappingId=<GetAtt ApiMappingId>, DomainName=<domain>) — expect ApiId=<api id>, Stage='$default'.
4. apigatewayv2:GetDomainName(DomainName=<domain>) and poll until DomainNameConfigurations[0].DomainNameStatus == AVAILABLE; read ApiGatewayDomainName.
5. Connect TCP to that ApiGatewayDomainName on port 443, wrap in TLS with server_hostname=<domain>, send GET / with Host: <domain>. Expected HTTP 200 with the upstream token; observed: the published host is not a host the emulator serves, so the connection target is rejected/unreachable.
