Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs.ecs-execution-role-missing-ecr-pull-permission-blocks-task cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected cloudwatch__ecr__ecs.ecs-task-definition-references-ecr-image-uri cloudwatch__ecr__ecs.ecs-task-fails-with-mismatched-ecr-image-uri
Issue-Key: cloudwatch__ecr__ecs.ecs-execution-role-missing-ecr-pull-permission-blocks-task|_prewarm_pull_through_cache#15|PublishedUrlRejected|url = f"{ctx.endpoint_url(auth['proxyEndpoint']).rstrip('/')}/v2/{repo_name}/manifests/{tag}"
Issue-Key: cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected|_prewarm_pull_through_cache#19|PublishedUrlRejected|url = f"{ctx.endpoint_url(auth['proxyEndpoint']).rstrip('/')}/v2/{repo_name}/manifests/{tag}"
Issue-Key: cloudwatch__ecr__ecs.ecs-task-definition-references-ecr-image-uri|_prewarm_pull_through_cache#21|PublishedUrlRejected|url = f"{ctx.endpoint_url(auth['proxyEndpoint']).rstrip('/')}/v2/{repo_name}/manifests/{tag}"
Issue-Key: cloudwatch__ecr__ecs.ecs-task-fails-with-mismatched-ecr-image-uri|_prewarm_pull_through_cache#21|PublishedUrlRejected|url = f"{ctx.endpoint_url(auth['proxyEndpoint']).rstrip('/')}/v2/{repo_name}/manifests/{tag}"
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 64b911b1aae6e61d0f454866e179f6ea9a0aa5ca

# cloudwatch__ecr__ecs: GetAuthorizationToken announces proxyEndpoint on an unserved <registryId>.dkr.ecr.<region>.localhost:<port> host, so every ECS-on-ECR task-definition image check is blocked before it can warm the registry

> _Note: this issue was identified against the code base at commit `64b911b1aae6e61d0f454866e179f6ea9a0aa5ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Cause 1 of 1: ECR GetAuthorizationToken publishes AuthorizationData.proxyEndpoint as `https://<registryId>.dkr.ecr.<region>.localhost:<port>` — an authority the emulator does not answer on. All four ECS-on-ECR checks in this group resolve that announced login URL to warm the registry (`<proxyEndpoint>/v2/<repositoryName>/manifests/<tag>`) before they exercise the task-definition image path, and all four abort there because the host is not one the emulator serves. The ECS behaviours under test (an execution role without ecr:BatchGetImage blocking the task, a cross-region ECR image URI being rejected at RegisterTaskDefinition, a task definition resolving a well-formed ECR image URI, and a task failing on a mismatched ECR image URI) are therefore never reached.

Failing checks for this cause: cloudwatch__ecr__ecs.ecs-execution-role-missing-ecr-pull-permission-blocks-task, cloudwatch__ecr__ecs.ecs-task-definition-cross-region-ecr-uri-rejected, cloudwatch__ecr__ecs.ecs-task-definition-references-ecr-image-uri, cloudwatch__ecr__ecs.ecs-task-fails-with-mismatched-ecr-image-uri.

AWS: Smithy (com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921) models GetAuthorizationToken -> GetAuthorizationTokenResponse.authorizationData : AuthorizationDataList (errors InvalidParameterException 400, ServerException 500). AuthorizationData$proxyEndpoint is documented as "The registry URL to use for this authorization token in a `docker login` command. The Amazon ECR registry URL format is https://aws_account_id.dkr.ecr.region.amazonaws.com. For example, https://012345678910.dkr.ecr.us-east-1.amazonaws.com." The `https://` scheme, the `.dkr.ecr.` label and the registry suffix (no port) are the fixed parts of the template; the account id and region are values from the caller and the serving region. On real AWS that authority is live and serves the Docker Registry HTTP API v2, which is why a client can log in to it and pull `<repositoryUri>:<tag>`, and why an ECS task definition's image URI addresses the same registry.

Emulator: the published value is `https://000000000000.dkr.ecr.us-west-2.localhost:<port>`. The harness's endpoint resolution refuses it before any request is issued: "endpoint_url was given https://000000000000.dkr.ecr.us-west-2.localhost:38651 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener" (simparity.published.PublishedUrlRejected, raised from context.py endpoint_route -> _published_target). The account id, region label, host and ports vary per run and are not the requirement; the requirement is that the announced authority is an address the emulator answers on.

The defect has a history: 20261118T005003Z-ecr-getauthorizationtoken-publishes-a-proxyendpoint-on-a-host.md described exactly this `<account>.dkr.ecr.<region>.localhost:<port>` proxyEndpoint and is marked FIXED, so the value has regressed or was never fixed for this arm. The open 20261121T083658Z-ecr-getauthorizationtoken-announces-a-proxyendpoint-that-is-not.md is a WIRE finding filed under service `ecr` for a bare `https://127.0.0.1:<port>` value and carries a fixture step key, not these behavioral check keys; the open 20261225T121506Z-cloudwatch-ecr-ecs-no-ecr-image-scan-event.md covers a different cause (ECR Image Scan event delivery) in this same group. Neither covers these four checks.

Why: a client that follows the ECR docs — read proxyEndpoint, log in, then push/pull `<repositoryUri>:<tag>` and hand the same URI to ECS RegisterTaskDefinition — cannot reach the registry at all. The ECR data plane is unusable from outside, and the whole ECS-pulls-from-ECR surface (execution-role permission enforcement, cross-region image-URI rejection, image-URI resolution and mismatched-URI task failure) is unexercisable.

Fix: the GetAuthorizationToken handler in the ECR service crate and the registry-endpoint composer it uses to build the login URL — announce an authority the emulator actually serves (its own host/port, or a per-resource registry listener) and make the registry v2 data plane answer on that authority, so a login and pull driven from proxyEndpoint reaches the registry the repositoryUri names and the ECS image-resolution path can run.

Traces: the four failing checks listed above are examples of the one cause.

## Evidence
Expected: ECR GetAuthorizationToken returns 200 with authorizationData[0].proxyEndpoint on a registry authority the emulator serves, so that `<proxyEndpoint>/v2/<repositoryName>/manifests/<tag>` is dialable with the Basic credential from authorizationToken; the checks then proceed to their ECS assertions (execution role lacking ECR pull permission blocks the task; a cross-region ECR image URI is refused at RegisterTaskDefinition; a valid ECR image URI resolves; a mismatched ECR image URI fails the task).

Actual: all four checks abort at simparity.published.PublishedUrlRejected before any ECS call under test, with the emulator-published value `https://000000000000.dkr.ecr.us-west-2.localhost:<port>`:
  - ecs-execution-role-missing-ecr-pull-permission-blocks-task: "...localhost:38651 ... its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:39701/<resource path>..."
  - ecs-task-definition-cross-region-ecr-uri-rejected: "...localhost:38671 ... needs http(s)://127.0.0.1:44299/..."
  - ecs-task-definition-references-ecr-image-uri: "...localhost:36073 ... needs http(s)://127.0.0.1:39961/..."
  - ecs-task-fails-with-mismatched-ecr-image-uri: "...localhost:37771 ... needs http(s)://127.0.0.1:42557/..."
The failing call site is common to all four: `url = f"{ctx.endpoint_url(auth['proxyEndpoint']).rstrip('/')}/v2/{repo_name}/manifests/{tag}"` after `auth = ecr.get_authorization_token()["authorizationData"][0]`. The differing ports and the account/region labels are per-run environment values and are not part of the requirement; the unserved announced host is.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. ECR CreateRepository and push an image (tag v1) to it.
3. Call ECR GetAuthorizationToken with no registryIds; read authorizationData[0].proxyEndpoint.
   Observe `https://<registryId>.dkr.ecr.<region>.localhost:<port>`, a host the emulator does not serve.
4. Issue `GET <proxyEndpoint>/v2/<repositoryName>/manifests/v1` with the Basic credential decoded from authorizationToken.
   Expected: the manifest is served (registry warm), so the ECS task-definition checks can proceed. Actual: the announced host is not the emulator's, so the request cannot be dialled.
5. Replay the four checks listed in trace_ids to confirm they all abort at that same step.
