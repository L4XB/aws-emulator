Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls
Issue-Key: cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls|_get#10|PublishedUrlRejected|target_url, route_headers = ctx.endpoint_route(url)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 64b911b1aae6e61d0f454866e179f6ea9a0aa5ca

# cloudwatch__ecr: GetAuthorizationToken announces proxyEndpoint on <registryId>.dkr.ecr.<region>.localhost:<port>, a host the emulator does not serve, so the registry v2 data plane is unreachable and RepositoryPullCount can never be driven

> _Note: this issue was identified against the code base at commit `64b911b1aae6e61d0f454866e179f6ea9a0aa5ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Cause 1 of 1: ECR GetAuthorizationToken publishes AuthorizationData.proxyEndpoint as `https://<registryId>.dkr.ecr.<region>.localhost:<port>`. That authority is a synthetic name the emulator does not answer on — it is neither one of the emulator's own hosts nor the address the client reached the emulator at — so every Docker Registry HTTP API v2 request a client builds from the announced login URL is undialable, and the pull traffic that AWS/ECR RepositoryPullCount is supposed to count can never be generated.

Failing check for this cause: cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls.

AWS: Smithy (com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921) models GetAuthorizationToken -> GetAuthorizationTokenResponse.authorizationData : AuthorizationDataList (errors InvalidParameterException 400, ServerException 500). AuthorizationData$proxyEndpoint is documented as "The registry URL to use for this authorization token in a `docker login` command. The Amazon ECR registry URL format is https://aws_account_id.dkr.ecr.region.amazonaws.com. For example, https://012345678910.dkr.ecr.us-east-1.amazonaws.com." The fixed parts of that template are the `https://` scheme, the `.dkr.ecr.` label and the registry suffix, with no port; the variable parts are the account id and the region taken from the caller and the serving region. On real AWS that authority is live: a client performs the login and then drives `GET /v2/<repositoryName>/manifests/<tag>` against it, and those completed pulls are what AWS/ECR RepositoryPullCount meters under the RepositoryName dimension alone (recorded behavior: a twin repository pushed the same way but never pulled from publishes nothing).

Emulator: the published value is `https://000000000000.dkr.ecr.us-west-2.localhost:41889`. The check's endpoint resolver refuses it before any request leaves: "endpoint_url was given https://000000000000.dkr.ecr.us-west-2.localhost:41889/v2/<repo>/manifests/v1 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener" (simparity.published.PublishedUrlRejected). The specific account id, region, host and port are per-environment values; the requirement is that the announced authority is an address the emulator answers on. Because the login URL is undialable, the six registry v2 pulls the check performs never happen and the RepositoryPullCount assertions are never reached.

The defect has a history: 20261118T005003Z-ecr-getauthorizationtoken-publishes-a-proxyendpoint-on-a-host.md described exactly this `<account>.dkr.ecr.<region>.localhost:<port>` value and is marked FIXED, so the value has regressed or the fix never covered the cloudwatch__ecr arm. The still-open 20261121T083658Z-ecr-getauthorizationtoken-announces-a-proxyendpoint-that-is-not.md is a WIRE finding against service `ecr` for a bare `https://127.0.0.1:<port>` proxyEndpoint; it carries a fixture step key, not this behavioral check's key, and it is filed under a different service token, so it does not cover this failure.

Why: a client that does what the ECR docs say — `docker login` against proxyEndpoint, then push/pull `<repositoryUri>:<tag>` — cannot reach the registry at all. The entire OCI/Docker Registry v2 data plane is unusable, and every ECR metric derived from data-plane traffic (RepositoryPullCount, and the absence of it on an unpulled twin) is unobservable.

Fix: the GetAuthorizationToken handler in the ECR service crate and the registry-endpoint composer it calls to build the login URL — the announced authority must be an address the emulator actually serves (its own host/port, or a per-resource registry listener), and the registry v2 data plane must answer on whatever authority is announced so that a pull driven through proxyEndpoint reaches the registry and is metered into AWS/ECR RepositoryPullCount.

Traces: cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls.

## Evidence
Expected: GetAuthorizationToken returns 200 with authorizationData[0].proxyEndpoint set to an `https://<registry authority>` the emulator serves, such that `<proxyEndpoint>/v2/<repositoryName>/manifests/<tag>` is dialable and a completed pull is metered into AWS/ECR RepositoryPullCount under the RepositoryName dimension alone, with a CloudWatch StandardUnit; a twin repository pushed identically but never pulled from publishes no RepositoryPullCount datapoint.

Actual: GetAuthorizationToken returns 200 with authorizationData[0].proxyEndpoint = `https://000000000000.dkr.ecr.us-west-2.localhost:41889`. The check aborts at simparity.published.PublishedUrlRejected: "endpoint_url was given https://000000000000.dkr.ecr.us-west-2.localhost:41889/v2/sim2real-cwecr-pulled-<id>/manifests/v1 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:40263/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener" (context.py endpoint_route -> _published_target). The account id, region label, host name, ports and repository id in that line are per-run/per-environment values and are not the requirement; the requirement is that the announced host is one the emulator answers on. No pull ever reaches the registry, so no RepositoryPullCount assertion is evaluated.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. ECR CreateRepository for two repositories and push a minimal image (tag v1) to each.
3. Call ECR GetAuthorizationToken with no registryIds and read authorizationData[0].proxyEndpoint.
   Observe it is `https://<registryId>.dkr.ecr.<region>.localhost:<port>`, a host the emulator does not serve.
4. Build `<proxyEndpoint>/v2/<repositoryName>/manifests/v1` and issue the registry v2 GET with the Basic credential from authorizationToken.
   Expected: the manifest is served and the pull is counted. Actual: the host does not resolve to the emulator, so the request cannot be made at all.
5. Replay cloudwatch__ecr.repository-pull-count-counts-the-registry-v2-pulls to confirm.
