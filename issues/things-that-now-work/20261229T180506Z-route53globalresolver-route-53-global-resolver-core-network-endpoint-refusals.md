Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: route53globalresolver.core-network-endpoint-non-routable-address-rejected route53globalresolver.core-network-endpoint-regional-scope-with-one-region-rejected route53globalresolver.core-network-endpoint-regions-outside-regional-scope-rejected route53globalresolver.requests-signed-for-a-region-other-than-us-east-2-rejected
Issue-Shape-Id: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Key: route53globalresolver.core-network-endpoint-non-routable-address-rejected|run#6|AssertionError|assert got == network_absent, f"{address}: expected the core network miss, got {got!r}"
Issue-Key: route53globalresolver.core-network-endpoint-regional-scope-with-one-region-rejected|run#13|AssertionError|assert got == (
Issue-Key: route53globalresolver.core-network-endpoint-regions-outside-regional-scope-rejected|run#10|AssertionError|assert got == (400, "ValidationException", _BOTH_SCOPES), (
Issue-Key: route53globalresolver.requests-signed-for-a-region-other-than-us-east-2-rejected|run#8|AssertionError|assert (status, code) == (404, "ResourceNotFoundException"), (
Issue-Finder-Service: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Trace-Services: com.amazonaws.route53globalresolver#EC2DNSGlobalResolverCustomerAPI
Issue-Commit: 495093fe9e5d32bda08a0817eff3b59bc385e22e

# Route 53 Global Resolver: core network endpoint refusals come from the wrong stage (coreNetworkArn never resolved, update validation runs after the lookup) and GetAccessToken is still a 501 stub

> _Note: this issue was identified against the code base at commit `495093fe9e5d32bda08a0817eff3b59bc385e22e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCoreNetworkEndpoint, UpdateCoreNetworkEndpoint, GetAccessToken

## Description
Three distinct root causes in the route53globalresolver control plane, all reached through the behavioral suite's validation and auth groups. The emulator answers each of these requests at the wrong stage of the request walk, so a client sees a different status, error code and message than AWS returns.

Cause 1 of 3: CreateCoreNetworkEndpoint never resolves `coreNetworkArn`, and refuses on the globalResolverId lookup instead.
AWS: CreateCoreNetworkEndpoint (POST /core-network-endpoints; Smithy: input `coreNetworkArn` ResourceArn @required, `globalResolverId` ResourceId @required, `ipAddresses` CoreNetworkEndpointDnsIpInputItems @required; errors ValidationException HTTP 400, ResourceNotFoundException HTTP 404). Recorded behavior: after the per-entry ipAddresses validation passes, the request resolves the core network named by `coreNetworkArn`, and an ARN that names no core network is refused with HTTP 400 `ValidationException` and the message `[GR-ERR11000] Core network not found for ARN: <coreNetworkArn>.` — fixed text `[GR-ERR11000] Core network not found for ARN: ` and a trailing `.`, with the ARN taken verbatim from the request's `coreNetworkArn` member. This refusal is reached even though the `globalResolverId` in the same request names no resolver, i.e. the core-network resolution precedes (or replaces) any resolver lookup.
Emulator: the handler validates the ipAddresses entries, then looks `input.global_resolver_id` up in state and returns HTTP 404 `ResourceNotFoundException` `[GR-ERR00309] No GlobalResolver found with the ID: <id>`; `coreNetworkArn` is only copied onto the stored record and is never resolved, so `[GR-ERR11000]` is never produced by any path.
Why: a client that creates an endpoint against a core network ARN that does not exist (a typo, a cross-account ARN, a core network in another Region) gets a 404 blaming the Global Resolver id instead of a 400 naming the unresolvable ARN. The two have different retry/handling semantics (404 vs 400) and different error codes, so SDK error branching and CloudFormation handler mapping both take the wrong path; the real ARN-not-found condition is undetectable.
Fix: the CreateCoreNetworkEndpoint handler — add resolution of `coreNetworkArn` against the core-network store and raise the `[GR-ERR11000]` ValidationException, ordered ahead of the globalResolverId lookup.
Traces: route53globalresolver.core-network-endpoint-non-routable-address-rejected (private IPv4 10.0.0.53 and unique-local IPv6 fd00::53 both pass routability validation and must reach the core-network miss); route53globalresolver.core-network-endpoint-regional-scope-with-one-region-rejected (a REGIONAL entry with two regions passes validation and must reach the same core-network miss).

Cause 2 of 3: UpdateCoreNetworkEndpoint runs its ipAddresses-entry validation AFTER the endpoint lookup, so an invalid entry is masked by a 404.
AWS: UpdateCoreNetworkEndpoint (PATCH /core-network-endpoints/{coreNetworkEndpointId}; Smithy: `updateIpAddresses` UpdateIpAddressList; entry member `regions` is documented as "The Amazon Web Services Regions in which the IP address applies when the region scope is REGIONAL", and `regionScope` as "Indicates whether the IP address applies to all Regions or only to the specific Regions that you identify"). Recorded behavior: an entry that carries `regionScope: ALL` together with a non-empty `regions` list is refused by request validation, BEFORE the endpoint is looked up, with HTTP 400 `ValidationException` and the message `[GR-ERR11008] Cannot specify both allRegions and an explicit regions list in regionScope.` (entirely fixed text, no request values). Its legal neighbours — ALL with no regions member, ALL with an empty list, REGIONAL with two regions — pass validation and only then reach the lookup, which for an absent id answers HTTP 404 `ResourceNotFoundException` `[GR-ERR00309] No CoreNetworkEndpoint found with the ID: <coreNetworkEndpointId>`.
Emulator: the handler looks the endpoint up first and returns the 404 `[GR-ERR00309] No CoreNetworkEndpoint found with the ID: ...` for the ALL+regions entry too; the entry validation (`updated_dns_ips`) only runs on the path after that lookup succeeds, so `[GR-ERR11008]` is never reachable for an endpoint id that does not exist, and may not be implemented at all.
Why: a malformed region scope is reported as a missing resource. A client correcting the "missing endpoint" instead of the mutually-exclusive scope members loops on the wrong fix, and validation that AWS performs independently of resource existence becomes conditional on it, so request-shaping tests and dry-run style probes get the wrong verdict.
Fix: the UpdateCoreNetworkEndpoint handler's stage ordering — validate `updateIpAddresses` entries (including the allRegions/regions mutual exclusion) before the endpoint lookup; add the `[GR-ERR11008]` rule to the shared entry validator if it is absent.
Traces: route53globalresolver.core-network-endpoint-regions-outside-regional-scope-rejected.

Cause 3 of 3: GetAccessToken answers HTTP 501 NotImplemented.
AWS: GetAccessToken (GET /tokens/{accessTokenId}; Smithy: `accessTokenId` ResourceId @required, @readonly; errors include ResourceNotFoundException HTTP 404). Recorded behavior: a token id that names no token is refused with HTTP 404 `ResourceNotFoundException` and the message `[GR-ERR00309] No AccessToken found with the ID: <accessTokenId>` — fixed text `[GR-ERR00309] No AccessToken found with the ID: ` plus the id taken from the request's `accessTokenId` path label.
Emulator: returns HTTP 501 with code `NotImplemented`; services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/src/ops/get_access_token.rs is still the scaffold stub (SCAFFOLDED marker at line 4, `Err(crate::scaffolded::Scaffolded::not_implemented("GetAccessToken"))` at line 185). Note the suite did NOT mark this check as covered by an auto-filed stub issue, and no open issue names GetAccessToken, so it is reported here; the only open issue in the repo is the CloudFormation resource-type one (20261209T124555Z-cloudformation-route53globalresolver-...), which does not cover it.
Why: 501 is not a modeled error for this operation, so every SDK client surfaces it as an unmodeled protocol failure rather than the ResourceNotFoundException it should branch on; token read-back after CreateAccessToken is impossible. Because the check stops at this 501, the same check's later assertions — that GetFirewallDomainList answers the analogous 404 `[GR-ERR00309] No FirewallDomainList found with the ID: <id>`, and that ListGlobalResolvers/GetAccessToken/GetFirewallDomainList signed for a Region other than us-east-2 are refused with HTTP 403 `InvalidSignatureException` and the message `Credential should be scoped to a valid region. ` — were never exercised and remain unverified.
Fix: implement the GetAccessToken handler in services/service-com-amazonaws-route53globalresolver-ec2dnsglobalresolvercustomerapi/src/ops/get_access_token.rs against the access-token store and delete the SCAFFOLDED marker.
Traces: route53globalresolver.requests-signed-for-a-region-other-than-us-east-2-rejected.

## Evidence
Cause 1 — route53globalresolver.core-network-endpoint-non-routable-address-rejected:
  expected: (400, 'ValidationException', '[GR-ERR11000] Core network not found for ARN: arn:aws:networkmanager::<account>:core-network/core-network-0<suffix>0000.')
  actual:   (404, 'ResourceNotFoundException', '[GR-ERR00309] No GlobalResolver found with the ID: sim2real-gr-16af5d555f7c')
  AssertionError: 10.0.0.53: expected the core network miss, got (404, 'ResourceNotFoundException', ...)
Same cause — route53globalresolver.core-network-endpoint-regional-scope-with-one-region-rejected:
  AssertionError: create with two regions: expected the core network lookup miss, got (404, 'ResourceNotFoundException', '[GR-ERR00309] No GlobalResolver found with the ID: sim2real-gr-5436b9a11e22')
  Handler: services/.../src/ops/create_core_network_endpoint.rs lines 209-228 validate ipAddresses, lines 240-245 return global_resolver_not_found, line 306 copies core_network_arn onto the record with no resolution anywhere.

Cause 2 — route53globalresolver.core-network-endpoint-regions-outside-regional-scope-rejected:
  expected: (400, 'ValidationException', '[GR-ERR11008] Cannot specify both allRegions and an explicit regions list in regionScope.')
  actual:   (404, 'ResourceNotFoundException', '[GR-ERR00309] No CoreNetworkEndpoint found with the ID: sim2real-cne-a46985793bc2')
  AssertionError: update with ALL and a regions list must be refused by validation, got (404, ...)
  The same check's neighbour entries (ALL alone, ALL + empty list, REGIONAL + two regions) correctly reached the 404, so the divergence is the stage the ALL+regions entry is refused at.
  Handler: services/.../src/ops/update_core_network_endpoint.rs lines 199-208 look the endpoint up, lines 213-245 only then call updated_dns_ips.

Cause 3 — route53globalresolver.requests-signed-for-a-region-other-than-us-east-2-rejected:
  expected: (404, 'ResourceNotFoundException', '[GR-ERR00309] No AccessToken found with the ID: <accessTokenId>')
  actual:   501 'NotImplemented'
  AssertionError: a us-east-2 signed GetAccessToken must reach the token lookup: 501 'NotImplemented'
  Handler: services/.../src/ops/get_access_token.rs line 4 'SCAFFOLDED, NOT IMPLEMENTED', line 185 Scaffolded::not_implemented("GetAccessToken"). ListGlobalResolvers in the same check was served correctly, so the emulator is up and only this operation is a stub.

## Steps to Reproduce
All against a client for region us-east-2 with endpoint_url of the emulator's route53globalresolver.us-east-2 host.

Cause 1: CreateCoreNetworkEndpoint(globalResolverId=<id that does not exist>, coreNetworkArn=<arn:aws:networkmanager::<account>:core-network/<name that does not exist>>, name=<id>, ipAddresses=[{ipv4Address: '10.0.0.53', dnsLabel: 'hub', regionScope: 'ALL'}]). Expect 400 ValidationException '[GR-ERR11000] Core network not found for ARN: <arn>.'; observe 404 ResourceNotFoundException '[GR-ERR00309] No GlobalResolver found with the ID: <id>'. Repeat with ipv6Address 'fd00::53', and with a REGIONAL entry carrying two regions — same divergence.

Cause 2: UpdateCoreNetworkEndpoint(coreNetworkEndpointId=<id that does not exist>, updateIpAddresses=[{ipv4Address: '192.0.2.10', dnsLabel: 'edge', regionScope: 'ALL', regions: ['us-east-2','us-west-2'], operation: 'ADD'}]). Expect 400 ValidationException '[GR-ERR11008] Cannot specify both allRegions and an explicit regions list in regionScope.'; observe 404 ResourceNotFoundException '[GR-ERR00309] No CoreNetworkEndpoint found with the ID: <id>'. The same call with the regions member omitted, with an empty regions list, or with regionScope REGIONAL correctly returns the 404.

Cause 3: GetAccessToken(accessTokenId=<id that does not exist>). Expect 404 ResourceNotFoundException '[GR-ERR00309] No AccessToken found with the ID: <id>'; observe HTTP 501 NotImplemented.
