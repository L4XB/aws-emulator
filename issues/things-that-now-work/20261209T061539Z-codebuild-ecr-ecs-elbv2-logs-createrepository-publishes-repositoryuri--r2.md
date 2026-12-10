Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Key: codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served|run#2|AssertionError|assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
Issue-Commit: 4ce7b4bed9775e04ad087d2c558adc1516a88e01

# codebuild__ecr__ecs__elbv2__logs: CreateRepository publishes repositoryUri on an unserved <registryId>.dkr.ecr.<region>.localhost:<port> authority, so the container CI/CD chain can never push or pull the image

> _Note: this issue was identified against the code base at commit `4ce7b4bed9775e04ad087d2c558adc1516a88e01`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
1 net-new root cause, surfacing on both container CI/CD-chain checks of this service group. Neither failing check is marked ALREADY FILED or OWNED in the replay report, so neither is covered by an existing issue's replay key.

Note on prior art: 20261206T014832Z-codebuild-ecr-ecs-elbv2-logs-createrepository-publishes-repositoryuri-on-an-unserved-registryid-dkr.md and 20261126T025732Z-codebuild-ecr-ecs-elbv2-logs-createrepository-announces-repositoryuri.md are marked fixed for this exact authority, and the divergence is present again in this replay (CreateRepository still answers 200, so this is not a refusal regression — the URI it publishes is still unserved). The open ECR-scoped issue 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md describes the same '.localhost' authority but carries WIRE replay keys for service 'ecr' only; it does not carry these behavioral check ids. The other open issues on these two checks (20261208T173735Z-codebuild-ecr-ecs-elbv2-logs-the-codebuild-ecr--r2.md, 20261207T053635Z-codebuild-ecr-ecs-elbv2-logs-the-unhealthy-build.md) are about the chain reaching no observable step; this replay fails earlier and deterministically, on the published repository URI, before any build is started.

Cause 1 of 1: the authority in ECR CreateRepository's repository.repositoryUri is not a host the emulator is reached on.
AWS: Smithy (com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921): CreateRepository -> CreateRepositoryResponse.repository: Repository; Repository.repositoryUri is documented as "The URI for the repository. You can use this URI for container image push and pull operations." On AWS that authority is the caller's registry DNS name, <registryId>.dkr.ecr.<region>.amazonaws.com, with path /<repositoryName>; the fixed parts of that template are the '.dkr.ecr.' label and the partition DNS suffix, while registryId, region and repositoryName are values taken from the account/region of the call and from the request. Because the model documents the URI as usable for push and pull, it must at the same time be an address the serving endpoint actually answers on.
Emulator: CreateRepository answers 200, but the published URI is of the form https://<registryId>.dkr.ecr.<region>.localhost:<port>/<repositoryName> — observed as 'https://000000000000.dkr.ecr.us-west-2.localhost:37395/<repo>' and 'https://000000000000.dkr.ecr.us-west-2.localhost:46141/<repo>' in the two checks (the registry id, region, repository name and port are per-run values; the defect is the '.localhost' zone and the fact that nothing is served on that name). The harness's own reachability predicate rejects it: "the emulator published https://<registryId>.dkr.ecr.<region>.localhost:<port>/<repo>: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The emulator for these runs answers only on its loopback data listener (127.0.0.1:39937 and 127.0.0.1:32919 respectively).
Why: a client doing exactly what the model documents — take repositoryUri from the create response and hand it to a container client for login/push/pull, or pin it as an ECS task-definition image or a CodeBuild buildspec push target — gets a name that resolves to no registry. The call succeeded, so there is no error to react to; the failure surfaces later as a name-resolution/connect failure. Every CodeBuild -> ECR -> ECS/ALB flow is unusable: no image can be pushed, no task definition can pull it, and the ALB can never serve the built body.
Fix: the ECR registry-URI construction shared by every Repository serializer (the CreateRepository handler/serializer and whatever derives the registry host for an account/region), together with the host/listener advertisement so the registry authority is a host the emulator answers on. Both properties are required at once: replacing the authority with a bare host:port restores reachability but re-breaks registry identity, which is the opposite divergence recorded by several other open ECR issues (e.g. 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md).
Traces: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image, codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served (both fail at the first assertion after _create_ecr_repo, line 44 / line 46 of the respective check: ctx.published_url_mismatch(f"https://{repo_uri}")).

## Evidence
Behavioral replay (simparity-behavioral-aws-v1): service group codebuild__ecr__ecs__elbv2__logs scored 0/2 (0%), 2 failed.

[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image
  check_..._cicdchain_alb_body_tracks_the_latest_codebuild_image.py, line 44, in run
    assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
  AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:37395/sim2real-xsvc-ecr-e11196bdc883: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:39937/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

[mismatch] codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served
  check_..._cicdchain_unhealthy_build_rollout_rejected_and_old_bytes_still_served.py, line 46, in run
    assert not (p := ctx.published_url_mismatch(f"https://{repo_uri}")), p
  AssertionError: the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:46141/sim2real-xsvc-ecr-0ef23620ba93: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:32919/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

Expected (AWS): CreateRepository 200 with repository.repositoryUri = <registryId>.dkr.ecr.<region>.amazonaws.com/<repositoryName> — an authority that both names the caller's registry and is reachable for push/pull (Smithy doc on Repository.repositoryUri: "The URI for the repository. You can use this URI for container image push and pull operations.").

Actual (emulator): CreateRepository 200 with repository.repositoryUri anchored in the '.localhost' zone plus the emulator's port, a name the emulator serves nothing on.

Fixed vs variable: the requirement is the '.dkr.ecr.' label plus the partition DNS suffix in the authority and /<repositoryName> as the path, on a host the serving endpoint answers on. The registry id (000000000000), region (us-west-2), repository names (sim2real-xsvc-ecr-*) and the ports (37395/39937, 46141/32919) above are per-run values from the request and environment, not part of the requirement.

## Steps to Reproduce
1. Point an AWS client at the emulator, noting the host:port it is actually reached on (the harness used 127.0.0.1:39937 and 127.0.0.1:32919 in the two runs).
2. Call ecr:CreateRepository with a fresh repositoryName in us-west-2 and read repository.repositoryUri from the 200 response.
   -> AWS: authority <registryId>.dkr.ecr.us-west-2.amazonaws.com, path /<repositoryName>.
   -> Emulator: authority <registryId>.dkr.ecr.us-west-2.localhost:<emulator port> — wrong zone and not a host the emulator answers on.
3. Use that URI as AWS documents it: resolve/connect to the authority, or hand it to docker login/push, or pin it as the image of an ECS task definition or the push target of a CodeBuild buildspec -> the name resolves to no registry, so nothing can be pushed or pulled.
4. Re-replay to confirm the fix: codebuild__ecr__ecs__elbv2__logs.cicdchain-alb-body-tracks-the-latest-codebuild-image and codebuild__ecr__ecs__elbv2__logs.cicdchain-unhealthy-build-rollout-rejected-and-old-bytes-still-served. Both assert ctx.published_url_mismatch(f"https://{repo_uri}") is empty immediately after creating the repository, and both must get past that assertion before the chain's build/rollout behavior can be graded at all.
