Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-domain-name-create-server-defaults
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-domain-name-create-server-defaults apigatewayv2-portal-create-update-delete-lifecycle apigatewayv2-portal-multiple-isolation
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigateway|CreateDomainName|2xx->2xx|$.domainNameConfigurations[*].apiGatewayDomainName
Issue-Key: apigateway|GetDomainName|2xx->2xx|$.domainNameConfigurations[*].apiGatewayDomainName
Issue-Key: apigateway|CreatePortal|2xx->2xx|$.endpointConfiguration.portalDefaultDomainName
Issue-Key: apigateway|GetPortal|2xx->2xx|$.endpointConfiguration.portalDefaultDomainName
Issue-Key: apigateway|UpdatePortal|2xx->2xx|$.endpointConfiguration.portalDefaultDomainName
Issue-Commit: 4d7027ab97c5c8cb5c95be76a92d96890787f013

# apigateway custom-domain and portal responses publish unroutable emulator-composed host names (5 causes)

> _Note: this issue was identified against the code base at commit `4d7027ab97c5c8cb5c95be76a92d96890787f013`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomainName

## Description
Five net-new causes, all the same fault: every response field through which API Gateway publishes a service-generated DNS name for a custom domain or a developer portal carries an emulator-internal authority instead — either a '.localhost' name the emulator does not serve, or a bare 'host:port' authority, which is not a domain name at all. All five must be closed before this issue is submitted.

Cause 1 of 5 — CreateDomainName (POST /v2/domainnames, modeled 201).
AWS: domainNameConfigurations[].apiGatewayDomainName is a service-generated, resolvable DNS hostname for the endpoint that fronts the custom domain — for a REGIONAL endpoint of the form d-<generated-id>.execute-api.<region>.amazonaws.com, for EDGE a CloudFront distribution name. Smithy: DomainNameConfiguration.ApiGatewayDomainName (jsonName apiGatewayDomainName, target __string) 'A domain name for the API', paired with DomainNameConfiguration.HostedZoneId 'The Amazon Route 53 Hosted Zone ID of the endpoint' — i.e. the value's contract is that it is a DNS name usable as the Route 53 alias / CNAME target and as the TLS SNI host for the domain. The region and the generated d-<id> label are variable; the '.execute-api.<region>.amazonaws.com' suffix form, and the fact that the name resolves to the endpoint actually serving the API, are the requirement.
Emulator: returns apiGatewayDomainName = 'd-<id>.execute-api.us-west-2.localhost' (replay verdict host_not_own) — a host the emulator does not answer on and that resolves nowhere near the address the response was served from. Status 201 matches; only this field diverges.
Why: a client (or Route 53 / CloudFormation / cdk) takes apiGatewayDomainName and uses it verbatim as an alias target or connects to it. A '.localhost' name is not served by the emulator, so the custom domain is unusable and every mapping built on it fails to connect.
Fix: the custom-domain address-publication path of the apigateway domain-name handler/serializer (whatever composes the published endpoint authority), so the published name is a DNS host the emulator actually serves.
Traces: apigatewayv2-domain-name-create-server-defaults#task#2.

Cause 2 of 5 — GetDomainName (GET /v2/domainnames/{DomainName}, 200).
AWS: the read echoes the same stored, resolvable apiGatewayDomainName described in cause 1 (Smithy: GetDomainNameResponse.DomainNameConfigurations -> DomainNameConfiguration.ApiGatewayDomainName).
Emulator: returns the same unserved 'd-<id>.execute-api.<region>.localhost' value (host_not_own) on the read path.
Why: a client that re-reads the domain to discover its alias target gets the same unroutable name, so the defect survives any 'read it back' recovery.
Fix: same component as cause 1 — the stored/published domain-name value, not just the create response.
Traces: apigatewayv2-domain-name-create-server-defaults#task#3.

Cause 3 of 5 — CreatePortal (POST /v2/portals, modeled 201).
AWS: endpointConfiguration.portalDefaultDomainName is a generated DNS domain name for the portal. Smithy: EndpointConfigurationResponse.PortalDefaultDomainName (jsonName portalDefaultDomainName, target __stringMin3Max256, required) 'The portal default domain name. This domain name is generated and managed by API Gateway', alongside PortalDomainHostedZoneId 'The portal domain hosted zone identifier' — so the value is a hostname, with no port, that can be resolved and used as a hosted-zone record target. The generated label is variable; being a port-free DNS name that resolves to the server that serves the portal is the requirement.
Emulator: returns portalDefaultDomainName = '127.0.0.1:35549' — a host:port authority (loopback literal plus the emulator's ephemeral data port), not a domain name.
Why: a client building a URL, a DNS record, or a TLS connection from portalDefaultDomainName gets a value that is not a hostname; anything that parses it as a DNS name (Route 53, a certificate's SNI, 'https://' + name) breaks.
Fix: the portal endpoint-configuration serializer/state that composes portalDefaultDomainName.
Traces: apigatewayv2-portal-create-update-delete-lifecycle#task#1 (also apigatewayv2-portal-multiple-isolation#task#1, #task#2).

Cause 4 of 5 — GetPortal (GET /v2/portals/{PortalId}, 200).
AWS: echoes the stored generated portalDefaultDomainName as in cause 3 (Smithy: GetPortalResponse.EndpointConfiguration -> EndpointConfigurationResponse.PortalDefaultDomainName).
Emulator: returns the same 'host:port' authority on the read path.
Why: same as cause 3, on the discovery path a client uses to learn the portal's address.
Fix: same component as cause 3.
Traces: apigatewayv2-portal-create-update-delete-lifecycle#task#2 (also #task#5, apigatewayv2-portal-multiple-isolation#task#4, #task#5).

Cause 5 of 5 — UpdatePortal (PATCH /v2/portals/{PortalId}, 200).
AWS: the update response carries the same generated portalDefaultDomainName; the portal's default domain is not changed by content edits.
Emulator: returns the same 'host:port' authority.
Why: same as cause 3, on the mutate-and-reread path.
Fix: same component as cause 3.
Traces: apigatewayv2-portal-create-update-delete-lifecycle#task#4.

Related open issues that do NOT carry these fixture steps' replay keys (so none of them covers these causes): 20261113T182955Z-apigateway-listportals-summaries-publish-a-host-port-portal.md (the ListPortals summary form of cause 3/4), 20261208T202905Z-acm-apigateway-apigatewayv2-cloudformati-acm-apigateway-apigatewayv2-cloudformation-getdomainname-publishes-apigatewaydomainname-as.md and 20261208T203536Z-apigatewayv2-a-custom-domain-s-published-apigatewaydomainname-d.md (the behavioral form of cause 1/2), 20261207T150523Z-apigateway-read-responses-publish-emulator-composed-addresses-cursors.md.

## Evidence
Cause 1 — CreateDomainName, expected 201 / actual 201, field $.domainNameConfigurations[0].apiGatewayDomainName: host_not_own; expected a shaped service-generated DNS host (d-<id>.execute-api.<region>.amazonaws.com form), got 'd-22ftwv00cl.execute-api.us-west-2.localhost'.
Cause 2 — GetDomainName, expected 200 / actual 200, same field, same host_not_own value.
Cause 3 — CreatePortal, expected 201 / actual 201, $.endpointConfiguration.portalDefaultDomainName: value_mismatch; expected a shaped generated DNS domain name, got '127.0.0.1:35549' (and '127.0.0.1:37995' in the isolation fixture — the port is per-run, the host:port FORM is the defect).
Cause 4 — GetPortal, expected 200 / actual 200, same field, got '127.0.0.1:35549'.
Cause 5 — UpdatePortal, expected 200 / actual 200, same field, got '127.0.0.1:35549'.
In every case the HTTP status matched; the divergence is the published address value. Per-run ports/ids above are illustrative, not requirements.

## Steps to Reproduce
1. Replay fixture apigatewayv2-domain-name-create-server-defaults: step task#2 (CreateDomainName) then task#3 (GetDomainName) and inspect domainNameConfigurations[0].apiGatewayDomainName — it must be a resolvable d-<id>.execute-api.<region>.amazonaws.com-form DNS name served by the emulator, not a '.localhost' name.
2. Replay fixture apigatewayv2-portal-create-update-delete-lifecycle: step task#1 (CreatePortal), task#2 (GetPortal), task#4 (UpdatePortal) and inspect endpointConfiguration.portalDefaultDomainName — it must be a port-free generated DNS domain name, not 'host:port'.
3. Cross-check apigatewayv2-portal-multiple-isolation#task#1/#task#2/#task#4/#task#5 for the same portal field.
