Issue-Source: trace-sweep-divergence
Issue-Trace: get-authorization-token-registry-ids-count-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: get-authorization-token-registry-ids-count-bound
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr|GetAuthorizationToken|2xx->2xx|$.authorizationData[*].proxyEndpoint
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 0aca573bb0aa42d604fdcec1cccf4b110d6fa462

# ecr GetAuthorizationToken proxyEndpoint is the emulator listener address, not the ECR registry URL

> _Note: this issue was identified against the code base at commit `0aca573bb0aa42d604fdcec1cccf4b110d6fa462`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Cause 1 of 1: when GetAuthorizationToken is called with a registryIds list (here the maximum of 10 ids), every element of authorizationData carries a proxyEndpoint that is the emulator's own loopback listener address instead of the ECR registry URL for the registry the token was issued for.

AWS: Smithy ECR (com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921) GetAuthorizationToken -> GetAuthorizationTokenResponse.authorizationData : AuthorizationDataList of AuthorizationData{authorizationToken, expiresAt, proxyEndpoint}; input GetAuthorizationTokenRequest.registryIds : GetAuthorizationTokenRegistryIdList @length(min 1, max 10) (deprecated); errors InvalidParameterException (400), ServerException (500). The model documents AuthorizationData$proxyEndpoint as "The registry URL to use for this authorization token in a `docker login` command. The Amazon ECR registry URL format is https://aws_account_id.dkr.ecr.region.amazonaws.com". So the value is always the scheme `https://` followed by the registry authority `<registryId>.dkr.ecr.<region>.amazonaws.com` with no port: the fixed text is the scheme, the `.dkr.ecr.` infix and the `.amazonaws.com` suffix; the variable parts are the registry id (from the caller's account / the requested registry id) and the serving region. That is the same authority the service reports in Repository$repositoryUri. Status is 200 on success; the recording for this step is 200 with every authorizationData[i].proxyEndpoint = `https://<registryId>.dkr.ecr.<region>.amazonaws.com`.

Emulator: the step is answered 200 with 10 authorizationData elements, but every element's proxyEndpoint is `https://<loopback-ip>:<port>` — the emulator's own data listener address (the replay shows `https://127.0.0.1:37395` for all ten indices, where the recording has `https://000000000000.dkr.ecr.us-west-2.amazonaws.com`). The host and port are per-environment values and are not themselves the requirement; the defect is that the announced value carries no registry id, no region and no `.dkr.ecr.<region>.amazonaws.com` authority at all, and it is a different authority from the `<registryId>.dkr.ecr.<region>.amazonaws.com/<repo>` repositoryUri values the same emulator returns from CreateRepository / DescribeRepositories.

Why: a client that does what AWS documents is broken two ways. `docker login`-style flows take proxyEndpoint verbatim as the registry to authenticate against and then push/pull `<repositoryUri>:<tag>`; because the authority in proxyEndpoint is not the authority in repositoryUri, the minted credential is scoped to a registry name no image reference ever uses. Clients that parse proxyEndpoint to recover the registry id or region (the standard way to derive the registry account from a token and to assemble image references, and the whole point of passing registryIds) get neither out of a bare IP:port and either fail or address the wrong registry. With a multi-id request this is worse: all ten elements collapse onto one identical loopback endpoint, so a caller cannot tell the ten registries apart.

Fix: the GetAuthorizationToken handler in the ECR service crate and the announced-endpoint composer it calls (the registry-endpoint helper in the crate's state module used to build the login URL). It must compose proxyEndpoint per returned element as `https://<registryId>.dkr.ecr.<region>.amazonaws.com` for that element's registry id and the serving region — the same authority already used for Repository$repositoryUri — rather than echoing the emulator's listener address, and the registry data plane must answer for that authority.

Related open issue that does NOT cover this step: 20261121T083658Z-ecr-getauthorizationtoken-announces-a-proxyendpoint-that-is-not.md reports the same member on fixture api-account-settings-and-authorization-token#task#6 (a no-registryIds call, keyed on the whole $.authorizationData[*] element); it does not carry this fixture step's replay key, and it does not cover the multi-element registryIds case where all ten endpoints are identical. 20261118T005003Z-ecr-getauthorizationtoken-publishes-a-proxyendpoint-on-a-host.md is a behavioral finding about an `<account>.dkr.ecr.<region>.localhost:<port>` value, a different value and a different family.

Traces: get-authorization-token-registry-ids-count-bound#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1, fixture get-authorization-token-registry-ids-count-bound, step task#1 (service ecr, operation GetAuthorizationToken), verdict mismatch, expected_status 200 / actual_status 200, affected_count 1, owned_by [] (no open issue carries this replay key).

Divergence key: service=ecr|GetAuthorizationToken|status=200->200|keys=$.authorizationData[0].proxyEndpoint,...,$.authorizationData[9].proxyEndpoint

Detail (all ten indices identical in form):
  $.authorizationData[0].proxyEndpoint: resource_not_identified (expected 'https://000000000000.dkr.ecr.us-west-2.amazonaws.com', got 'https://127.0.0.1:37395')
  ... through $.authorizationData[9].proxyEndpoint, same expected/actual pair.

Expected: 200 with each authorizationData[i].proxyEndpoint = `https://<registryId>.dkr.ecr.<region>.amazonaws.com` — fixed text `https://`, `.dkr.ecr.`, `.amazonaws.com`, no port; variable parts the registry id and the serving region taken from the request and the emulator's state.

Actual: 200 with each authorizationData[i].proxyEndpoint = the emulator's own listener address `https://<ip>:<port>` (observed `https://127.0.0.1:37395`), carrying no registry id and no region, and differing from the `<registryId>.dkr.ecr.<region>.amazonaws.com` authority this same emulator publishes in Repository$repositoryUri. The particular IP and port are per-environment and are not the requirement.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Replay fixture get-authorization-token-registry-ids-count-bound, step task#1 (ECR GetAuthorizationToken) from trace set simparity-wire-aws-v1.
3. Or by hand: call ECR GetAuthorizationToken with a registryIds list of 10 registry ids and read authorizationData[*].proxyEndpoint. Observe every element is `https://<emulator-host>:<port>` rather than `https://<registryId>.dkr.ecr.<region>.amazonaws.com`.
4. Call CreateRepository or DescribeRepositories in the same account and compare repository.repositoryUri, whose authority is `<registryId>.dkr.ecr.<region>.amazonaws.com` — a different registry authority from the one the token was issued for.
