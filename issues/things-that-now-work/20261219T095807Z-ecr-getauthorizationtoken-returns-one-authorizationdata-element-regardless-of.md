Issue-Source: trace-sweep-divergence
Issue-Trace: get-authorization-token-registry-ids-count-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-authorization-token-registry-ids-count-bound
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|GetAuthorizationToken|2xx->2xx|$.authorizationData[*].proxyEndpoint
Issue-Related: 20261121T083658Z-ecr-getauthorizationtoken-announces-a-proxyendpoint-that-is-not.md
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: d19dad91d5dd56cb70c0395bf55107b93f63d1ca

# ecr GetAuthorizationToken returns one authorizationData element regardless of registryIds

> _Note: this issue was identified against the code base at commit `d19dad91d5dd56cb70c0395bf55107b93f63d1ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Cause 1 of 1: GetAuthorizationToken ignores the cardinality of the request's registryIds list and always answers with exactly ONE authorizationData element, so a request naming N registry ids comes back with one element instead of N.

AWS: Smithy (ECR AmazonEC2ContainerRegistry_V20150921) models GetAuthorizationTokenRequest.registryIds as GetAuthorizationTokenRegistryIdList with @length min 1 / max 10, and documents GetAuthorizationTokenResponse.authorizationData as "A list of authorization token data objects that correspond to the registryIds values in the request." The response is therefore positionally correspondent with the request list: one AuthorizationData{authorizationToken, expiresAt, proxyEndpoint} per requested registry id, in request order, status 200 (modeled errors: InvalidParameterException 400, ServerException 500). The recording confirms this: the request carries the maximum of 10 registry ids and the recorded response carries authorizationData[0..9], every element bearing proxyEndpoint `https://<registryId>.dkr.ecr.<region>.amazonaws.com` (fixed text: the `https://` scheme, the `.dkr.ecr.` and `.amazonaws.com` labels, no port; variable parts: the registry id from the request/caller account and the serving region — the recording's `000000000000` and `us-west-2` are this run's values filling that template, not part of it).

Emulator: the step is answered 200 but with a single-element authorizationData. Replay reports $.authorizationData[1] through $.authorizationData[9] each as `missing (expected {...}, got None)` — nine of the ten elements are simply absent — and the one element present does not identify as any recorded element ($.authorizationData[0].proxyEndpoint: resource_not_identified, expected `https://000000000000.dkr.ecr.us-west-2.amazonaws.com`). The emulator mints one token for the calling account and never fans out over the requested registry ids.

Why: a client that does what the model documents indexes authorizationData positionally against the registryIds it sent, or zips the two lists, to obtain the credential for each registry it intends to talk to. Against the emulator every lookup past the first is out of range: a multi-registry `docker login` loop, a cross-account pull helper, or any code asserting len(authorizationData) == len(registryIds) fails or silently authenticates only the first registry, while the single element returned does not even name the registry it was issued for.

Fix: the GetAuthorizationToken handler in the ECR service crate — its response builder must iterate the request's registryIds and emit one AuthorizationData per id (in request order), falling back to the caller's own registry id only when registryIds is absent, instead of unconditionally emitting a single element. The per-element proxyEndpoint must be composed as `https://<registryId>.dkr.ecr.<region>.amazonaws.com` for that element's registry id.

Related open issue that does NOT cover this step: 20261121T083658Z-ecr-getauthorizationtoken-announces-a-proxyendpoint-that-is-not.md owns the proxyEndpoint-authority fault on fixture api-account-settings-and-authorization-token#task#6 (a no-registryIds call, single element expected); it carries that fixture step's replay key, not this one, and says nothing about the element COUNT, which is the fault here.

Traces: get-authorization-token-registry-ids-count-bound#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture get-authorization-token-registry-ids-count-bound, step task#1 (service ecr, operation GetAuthorizationToken), verdict mismatch, expected_status 200 / actual_status 200, affected_count 1, owned_by empty (no open issue carries this replay key).

Divergence key: service=ecr|GetAuthorizationToken|status=200->200|keys=$.authorizationData[0].proxyEndpoint,$.authorizationData[1],$.authorizationData[2],$.authorizationData[3],$.authorizationData[4],$.authorizationData[5],$.authorizationData[6],$.authorizationData[7],$.authorizationData[8],$.authorizationData[9]

Detail (abridged, same form for indices 1..9):
  $.authorizationData[1]: missing (expected {'authorizationToken': '<shaped-not-asserted>', 'expiresAt': '<shaped-not-asserted>', 'proxyEndpoint': 'https://000000000000.dkr.ecr.us-west-2.amazonaws.com'}, got None)
  ... through ...
  $.authorizationData[9]: missing (expected {'authorizationToken': '<shaped-not-asserted>', 'expiresAt': '<shaped-not-asserted>', 'proxyEndpoint': 'https://000000000000.dkr.ecr.us-west-2.amazonaws.com'}, got None)
  $.authorizationData[0].proxyEndpoint: resource_not_identified (expected 'https://000000000000.dkr.ecr.us-west-2.amazonaws.com')

Expected: 200 with authorizationData holding one AuthorizationData per requested registry id (10 here, the modeled @length max), in request order, each proxyEndpoint being `https://<registryId>.dkr.ecr.<region>.amazonaws.com`.

Actual: 200 with authorizationData holding exactly one element; indices 1..9 absent, and element 0 announcing an endpoint that is not the requested registry's authority. The count, not the recording's particular registry id or region, is the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay fixture get-authorization-token-registry-ids-count-bound, step task#1 (ECR GetAuthorizationToken) from trace set simparity-wire-aws-v1.
3. Or by hand: call ECR GetAuthorizationToken with registryIds set to 10 registry ids (the modeled maximum).
4. Observe the response is 200 but authorizationData has length 1, not 10; indices 1..9 do not exist. Repeat with 2 or 5 ids and observe the length is always 1.
5. Read authorizationData[0].proxyEndpoint and observe it is not `https://<registryId>.dkr.ecr.<region>.amazonaws.com` for the first requested registry id.
