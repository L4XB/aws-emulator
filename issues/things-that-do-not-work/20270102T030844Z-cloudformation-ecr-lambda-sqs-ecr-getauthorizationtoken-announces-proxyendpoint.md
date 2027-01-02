Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves
Issue-Key: cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves|run#18|AssertionError|assert not bad, f"registry endpoint {registry_url!r}: {bad}"
Issue-Finder-Service: com.amazonaws.sqs#AmazonSQS
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 9be9b8f398fa795050a7547304b11823046ebf36

# cloudformation__ecr__lambda__sqs: ECR GetAuthorizationToken announces proxyEndpoint on an <account>.dkr.ecr.<region>.localhost host the emulator does not serve, so the registry it publishes is unreachable

> _Note: this issue was identified against the code base at commit `9be9b8f398fa795050a7547304b11823046ebf36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAuthorizationToken

## Description
Cause 1 of 1: ECR's GetAuthorizationToken publishes a registry address that is not an address the emulator is reachable on, so the registry the stack's RepositoryUri output is supposed to agree with cannot be reached at all.

AWS: Smithy (ECR) — AuthorizationData.proxyEndpoint is documented as "The registry URL to use for this authorization token in a `docker login` command. The Amazon ECR registry URL format is `https://aws_account_id.dkr.ecr.region.amazonaws.com`". On real AWS that name resolves and the registry's OCI Distribution v2 data plane answers on it; the same host is the authority of Repository.repositoryUri (`<registry host>/<repositoryName>`), which Fn::GetAtt <AWS::ECR::Repository>.RepositoryUri carries into a stack Output. The requirement an emulator inherits is that the published registry address is one the emulator actually serves: either its own endpoint authority, or a per-resource listener host it answers on. The fixed part of the contract is "the announced registry endpoint is the address the registry is served on"; the account id, region, host suffix and port are values taken from the request/environment, never from one recording.

Emulator: GetAuthorizationToken returns authorizationData[0].proxyEndpoint as `https://<accountId>.dkr.ecr.<region>.localhost:<port>` — a name shaped after the real AWS registry DNS name but which the emulator does not serve and which does not resolve to it. The replay's harness check rejected it: "the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:35837: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener". The account id, region and both ports in that line are per-run values filling the template; the divergence is that the announced authority is not one the emulator answers on.

Why: a client that does what AWS documents — take proxyEndpoint, `docker login` to it, then push/pull at `<that host>/<repositoryName>` — is sent to a host that does not exist in this environment. Every image build/push pipeline that reads either GetAuthorizationToken or a stack's RepositoryUri output dead-ends with a name-resolution/connection failure, and neither ECR nor CloudFormation reports an error to explain it. It also makes the repositoryUri-vs-registry-host agreement unverifiable, because neither address is served.

Fix: the component that mints ECR's published registry address for AuthorizationData.proxyEndpoint (and, consistently, DescribeRegistry's endpoint and the authority of Repository.repositoryUri) — it must be derived from the address the emulator is actually reached on, not composed from the real-AWS `<account>.dkr.ecr.<region>` DNS template.

Related but NOT covering this: the open issue 20261230T032802Z-cloudformation-ecr-lambda-sqs-a-stack-published-repositoryuri.md is keyed on the later assertion in this same check (repositoryUri's netloc disagreeing with the registry URL's netloc) and does not cover the registry endpoint itself being unserved; the check now fails earlier, at the proxyEndpoint address. Open issues 20270102T014647Z-cloudwatch-ecr-getauthorizationtoken-announces-proxyendpoint-on-registryid-dkr.md, 20270102T014647Z-cloudwatch-ecr-ecs-getauthorizationtoken-announces-proxyendpoint-on-an.md and 20270102T005941Z-sagemaker-image-version-lifecycle-is-blocked-by-ecr.md describe the same emulator behaviour but are filed under other service headings and do not carry this check's replay key.

Traces: cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves

## Evidence
From the behavioral replay output:

```
#### [mismatch] cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves
File "check_..._deploy_repository_queue_and_function_url_outputs_are_the_addresses_each_service_serves.py", line 265, in run
assert not bad, f"registry endpoint {registry_url!r}: {bad}"
AssertionError: registry endpoint 'https://000000000000.dkr.ecr.us-west-2.localhost:35837': the emulator published https://000000000000.dkr.ecr.us-west-2.localhost:35837: its host is not one of the emulator's own hosts; a customer of the emulator needs http(s)://127.0.0.1:36629/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener
```

The check reads `registry_url = ecr.get_authorization_token()["authorizationData"][0]["proxyEndpoint"]` and then asserts `ctx.published_url_mismatch(registry_url, labels=(ctx.account, "dkr", "ecr", ctx.region))` is empty.

Expected: proxyEndpoint is an `https://<host>:<port>` the emulator serves (its own endpoint authority, or a per-resource listener host), with the account/`dkr`/`ecr`/region labels permitted only as labels of a host it actually answers on. Repository.repositoryUri is then `<that authority>/<repositoryName>`.

Actual: proxyEndpoint is `https://<accountId>.dkr.ecr.<region>.localhost:<port>`, a host the emulator does not serve. The account id `000000000000`, region `us-west-2` and the ports `35837`/`36629` are per-run values; the defect is the unserved authority, not those values.

## Steps to Reproduce
1. git_clone() and run_behavioral_suite().
2. Re-replay cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves.
3. Or directly: CreateStack with an AWS::ECR::Repository (plus an Output of Fn::GetAtt <Repo>.RepositoryUri) and wait for CREATE_COMPLETE.
4. Call ECR GetAuthorizationToken and read authorizationData[0].proxyEndpoint.
5. Observe the returned authority is `<accountId>.dkr.ecr.<region>.localhost:<port>`; attempt to connect to it — the emulator does not serve that host, so the registry the token authorizes (and the stack's RepositoryUri that must share its authority) is unreachable.
