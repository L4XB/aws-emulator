Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-domain-routing-rule-bogus-child-and-bounds
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-domain-routing-rule-bogus-child-and-bounds
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2|GetDomainName|2xx->2xx|$.domainNameConfigurations[*].apiGatewayDomainName
Issue-Commit: 4d7027ab97c5c8cb5c95be76a92d96890787f013

# apigatewayv2 GetDomainName publishes apiGatewayDomainName as an unserved .localhost host

> _Note: this issue was identified against the code base at commit `4d7027ab97c5c8cb5c95be76a92d96890787f013`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDomainName

## Description
Cause 1 of 1 — GetDomainName (GET /v2/domainnames/{DomainName}, modeled 200) on the apigatewayv2 wire.
AWS: domainNameConfigurations[].apiGatewayDomainName is the service-generated, resolvable DNS hostname of the endpoint fronting the custom domain — for a REGIONAL endpoint of the d-<generated-id>.execute-api.<region>.amazonaws.com form. Smithy: DomainNameConfiguration.ApiGatewayDomainName (jsonName apiGatewayDomainName) 'A domain name for the API', with DomainNameConfiguration.HostedZoneId 'The Amazon Route 53 Hosted Zone ID of the endpoint' — the value's contract is a DNS name usable as the Route 53 alias/CNAME target and the TLS SNI host for the domain. The generated d-<id> label and the region are variable; the suffix form and the fact that the name resolves to the endpoint that actually serves the API are the requirement.
Emulator: GetDomainName answers 200 but returns apiGatewayDomainName = 'd-<id>.execute-api.us-west-2.localhost' — replay verdict host_not_own: a host the emulator does not answer on and that does not resolve to the address the response was served from.
Why: a client, Route 53 record, CloudFormation/CDK stack or TLS client takes apiGatewayDomainName verbatim as its connection or alias target. A '.localhost' name is served by nothing, so the custom domain built on it can never be reached and every API mapping hung off it is dead.
Fix: the apigatewayv2 domain-name read handler / its serializer and the stored domain-name record that composes the published endpoint authority — it must publish a DNS host the emulator serves.
Traces: apigatewayv2-domain-routing-rule-bogus-child-and-bounds#task#3.

Related open issues that do NOT carry this step's replay key, so none of them covers it: 20261208T203536Z-apigatewayv2-a-custom-domain-s-published-apigatewaydomainname-d.md, 20261208T202905Z-acm-apigateway-apigatewayv2-cloudformati-acm-apigateway-apigatewayv2-cloudformation-getdomainname-publishes-apigatewaydomainname-as.md, 20261115T205932Z-apigatewayv2-a-custom-domain-s-apigatewaydomainname-is-announced.md.

## Evidence
GetDomainName, expected status 200 / actual 200. $.domainNameConfigurations[0].apiGatewayDomainName: host_not_own — expected a shaped service-generated DNS host (d-<id>.execute-api.<region>.amazonaws.com form), got 'd-22ftwv00cl.execute-api.us-west-2.localhost'. The generated id in that string is per-run; the '.localhost' suffix and the fact that the host is not one the emulator serves are the divergence.

## Steps to Reproduce
1. Replay fixture apigatewayv2-domain-routing-rule-bogus-child-and-bounds, step task#3 (GetDomainName).
2. Read domainNameConfigurations[0].apiGatewayDomainName from the 200 body.
3. Expect a resolvable d-<id>.execute-api.<region>.amazonaws.com-form DNS name that the emulator serves; observe 'd-<id>.execute-api.us-west-2.localhost'.
