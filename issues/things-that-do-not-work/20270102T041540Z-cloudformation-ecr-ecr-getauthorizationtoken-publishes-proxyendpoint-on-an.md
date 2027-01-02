Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr.deploy-ecr-repository-creation-template-update-replace-and-create-on-push
Issue-Key: cloudformation__ecr.deploy-ecr-repository-creation-template-update-replace-and-create-on-push|_registry_endpoint_and_auth#46|PublishedUrlRejected|return ctx.endpoint_url(data["proxyEndpoint"].rstrip("/")), {"Authorization": f"Basic {data['authorizationToken']}"}
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 8d470ca6ab851662c2cc3eea359b19d72b828831

# cloudformation__ecr: ECR GetAuthorizationToken publishes proxyEndpoint on an <account>.dkr.ecr.<region>.localhost:<port> host the emulator does not serve, so the registry push that an AWS::ECR::RepositoryCreationTemplate must govern can never be made

> _Note: this issue was identified against the code base at commit `8d470ca6ab851662c2cc3eea359b19d72b828831`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Cause 1 of 1: GetAuthorizationToken announces a registry endpoint on a host that is not an address the emulator answers on, so no caller can reach the OCI/Docker Registry v2 data plane it names, and every behaviour that depends on a push (here: the settings an AWS::ECR::RepositoryCreationTemplate applies to the repository ECR auto-creates on first push) is unreachable.

AWS: Smithy (com.amazonaws.ecr) AuthorizationData.proxyEndpoint -> ProxyEndpoint, documented as "The registry URL to use for this authorization token in a docker login command. The Amazon ECR registry URL format is https://aws_account_id.dkr.ecr.region.amazonaws.com". On AWS that authority resolves and serves the registry API (/v2/<repo>/blobs/uploads/, /v2/<repo>/manifests/<ref>), so a client that takes proxyEndpoint verbatim, logs in with the Basic credentials from authorizationToken and PUTs a manifest for a repository that does not exist yet gets it created under the matching AWS::ECR::RepositoryCreationTemplate prefix (HTTP 201 with Docker-Content-Digest). The requirement is the invariant, not a literal host: the announced authority must be one the emulator itself serves for that registry — either the emulator's own host:port or a per-resource listener it answers on — and the repository path under it must be addressable.

Emulator: GetAuthorizationToken returns proxyEndpoint "https://<account-id>.dkr.ecr.<region>.localhost:<port>" (replay shows the 12-digit account id, the region and an ephemeral port), while the emulator is reached on 127.0.0.1:<its own port>. That name is not one of the emulator's own hosts and resolves/routes nowhere, so the check's first use of the published endpoint fails outright: simparity.published.PublishedUrlRejected: "endpoint_url was given https://<account>.dkr.ecr.<region>.localhost:<port> (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". No blob upload is initiated, no manifest is PUT, and the auto-create-on-push half of the check is never exercised.

Why: a client that does what the ECR documentation says — docker login to proxyEndpoint, then push — cannot reach the registry at all. Pushes, pulls, pull-through caches, and every CloudFormation resource whose effect is only observable after a push (AWS::ECR::RepositoryCreationTemplate's imageTagMutability, lifecycle policy and repository policy applied to the repository created on first push) are unusable, even though the control-plane calls all answer.

Fix: the ECR handler that builds AuthorizationData.proxyEndpoint (and the registry-host helper it shares with repositoryUri) must publish the address the emulator actually serves this registry on, and that address must route the /v2/... registry paths for the repository. Related open issues name the same root cause in other service groupings and do NOT cover this check: 20270102T014647Z-cloudwatch-ecr-getauthorizationtoken-announces-proxyendpoint-on-registryid-dkr.md, 20270102T030844Z-cloudformation-ecr-lambda-sqs-ecr-getauthorizationtoken-announces-proxyendpoint.md, 20270102T005941Z-sagemaker-image-version-lifecycle-is-blocked-by-ecr.md, and the repositoryUri variants (20261225T043740Z-ecr-describerepositories-serves-repository-repositoryuri-as-the-emulator--r3.md, 20261230T032802Z-cloudformation-ecr-lambda-sqs-a-stack-published-repositoryuri.md) — fixing the shared host derivation should close them together, but this check must be re-replayed to confirm.

Traces: cloudformation__ecr.deploy-ecr-repository-creation-template-update-replace-and-create-on-push (mismatch).

## Evidence
Expected: GetAuthorizationToken.proxyEndpoint is a registry URL the emulator serves (per AWS: https://<aws_account_id>.dkr.ecr.<region>.amazonaws.com; in the emulator, an address it answers on), and a POST /v2/<prefix>/<name>/blobs/uploads/ + PUT /v2/<prefix>/<name>/manifests/v1 against it answers 202 then 201 with Docker-Content-Digest equal to the pushed manifest's sha256, auto-creating the repository under the AWS::ECR::RepositoryCreationTemplate prefix with its IMMUTABLE imageTagMutability, lifecycle policy and repository policy.
Actual: proxyEndpoint is published as https://<account-id>.dkr.ecr.<region>.localhost:<port> while the emulator is reached on 127.0.0.1:<port>; the harness refuses the published URL before any registry request is made — simparity.published.PublishedUrlRejected: "endpoint_url was given https://000000000000.dkr.ecr.us-west-2.localhost:38975 (published by the emulator or built by the check): its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:42823/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener" (host/port values are per-run; the defect is the announced host not being one the emulator serves).

## Steps to Reproduce
1. CreateStack with an AWS::ECR::RepositoryCreationTemplate whose Prefix, ImageTagMutability=IMMUTABLE, LifecyclePolicy and RepositoryPolicy are set, and wait for CREATE_COMPLETE (then update it so the Prefix replacement lands).
2. Call ecr:GetAuthorizationToken and read authorizationData[0].proxyEndpoint.
3. Take that URL verbatim as the registry base and POST <proxyEndpoint>/v2/<prefix>/<name>/blobs/uploads/ with the Basic credentials decoded from authorizationToken.
4. Observe the published host is <account>.dkr.ecr.<region>.localhost:<port>, which the emulator does not serve: the request never reaches the registry, so the manifest PUT that must auto-create the repository (201 + Docker-Content-Digest) and the subsequent DescribeRepositories/GetLifecyclePolicy/GetRepositoryPolicy/DescribeImages assertions can never run.
Replay: cloudformation__ecr.deploy-ecr-repository-creation-template-update-replace-and-create-on-push
