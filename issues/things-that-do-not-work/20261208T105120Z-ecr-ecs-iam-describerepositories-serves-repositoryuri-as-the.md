Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr__ecs__iam.e2e-ecracc-ecs-services-ecr-access-check-lifecycle
Issue-Key: ecr__ecs__iam.e2e-ecracc-ecs-services-ecr-access-check-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Commit: e583e5a203fec3f31bb3f6baf53952184cd25de8

# ecr__ecs__iam: DescribeRepositories serves repositoryUri as the emulator's bare host:port, so an ECS/ECR access walk cannot recover the registry id or region

> _Note: this issue was identified against the code base at commit `e583e5a203fec3f31bb3f6baf53952184cd25de8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
Cause 1 of 1: the `repositoryUri` member of the ECR `Repository` shape is serialized as the emulator's own listening socket address followed by the repository name, instead of an ECR registry DNS authority. Failing check: ecr__ecs__iam.e2e-ecracc-ecs-services-ecr-access-check-lifecycle (phase 2/4 'solve').

AWS: Smithy (services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921) `Repository$repositoryUri` — "The URI for the repository. You can use this URI for container image `push` and `pull` operations." AWS composes the value as `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>`. The FIXED part of that template is the label ordering and the literal labels `dkr` and `ecr` in the positions `<registryId>.dkr.ecr.<region>.`, with no port component, and a path component equal exactly to `Repository$repositoryName`. The VARIABLE parts come from state and the request: `registryId` is the 12-digit account id owning the registry (equal to the calling account and to `Repository$registryId` in the same body), `region` is the region of the call, `repositoryName` is the name asked for. The structural rule — not any one run's account id, region, repository name or DNS suffix — is the requirement. No status or error-code divergence is involved: the HTTP 200 body is wrong.

Emulator: DescribeRepositories answers HTTP 200 with `$.repositories[0].repositoryUri` equal to the emulator's bare socket plus the repository name — in the replay, an authority of the form `<emulator-host>:<emulator-port>` followed by `/<repositoryName>`. There is no registry-id label, no `dkr` label, no `ecr` label and no region label, and an explicit port is present, so splitting the value on the first '/' yields an authority whose first label is a dotted-quad octet rather than the registry id, and `host.startswith(f"{account}.dkr.ecr.{region}.")` is false. Everything else the six-operation walk derives (service count, the task-definition revision, the container image, the absent execution role, the policy-free task role) is correct; only the URI diverges.

Why: a client that uses the field as documented cannot. `docker login`/`push`/`pull` against the value addresses the emulator's control-plane socket, not a registry; and any consumer that derives an ECS task-definition `image`, a Lambda `ImageUri`, a buildspec push target or an EKS pod image from it, or that parses the authority to recover the registry id and region (cross-account/cross-region checks, resource-policy conditions, an "can this task pull its image" audit exactly like this check's), gets a value from which none of that is recoverable. Because the authority is the per-run socket, artifacts built from the API's own answer are also not reproducible across runs.

Fix: the ECR `Repository` serializer / the component that computes `repositoryUri` from state (registry id, region, repository name) must emit a registry DNS authority of the documented shape, and the authority it announces should be one the emulator actually answers on (publish the registry-DNS form AND serve that host, e.g. via a host alias) rather than trading one half for the other.

Related already-open issues, none of which carries this check's replay key: 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md (same field, check ecr.ecsdeploy-repository-config-round-trips), 20261129T200734Z-ecr-repositoryuri-is-published-on-the-unserved-localhost.md, 20261124T024116Z-cloudformation-cloudwatch-ecr-ecs-elbv2-logs-a-repository.md and 20261205T234024Z-ecr-public-registryuri-and-repositoryuri-are-built-from.md. Fixing the shared serializer should close them together, but this check is not covered by any of them.

Traces: ecr__ecs__iam.e2e-ecracc-ecs-services-ecr-access-check-lifecycle — assertion in check_ecr__ecs__iam_e2e_ecracc_ecs_services_ecr_access_check_lifecycle.py at the `host.startswith(f"{ctx.account}.dkr.ecr.{ctx.region}.")` check inside phase 'solve' (run() ~line 858 of the inlined check, raised through _Journal.phase at line 156).

## Evidence
Suite: cloudformation/ECR/ECS group `ecr__ecs__iam` scored 0/1; this is the only check in it and it is not owned by any open issue.

[mismatch] ecr__ecs__iam.e2e-ecracc-ecs-services-ecr-access-check-lifecycle
  File "check_ecr__ecs__iam_e2e_ecracc_ecs_services_ecr_access_check_lifecycle.py", line 156, in phase
    raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
  AssertionError: [phase 2/4 solve] the resolved repository URI '127.0.0.1:34967/sim2real-ecracc-e2e-33bf7f10d4dd-repository-06a786c1eae7' must address 'sim2real-ecracc-e2e-33bf7f10d4dd-repository-06a786c1eae7' in this account and region

The assertion under test is:
    host, _, path = answer["repo_uri"].partition("/")
    assert path == est["repo"] and host.startswith(f"{ctx.account}.dkr.ecr.{ctx.region}.")

Expected (AWS): HTTP 200 and `$.repositories[0].repositoryUri` == `<registryId>.dkr.ecr.<region>.<dns-suffix>/<repositoryName>` — authority's first label is the 12-digit registry id (equal to the calling account), then the literal labels `dkr` and `ecr`, then the request region and at least one suffix label; no port; path == repositoryName.
Actual (emulator): HTTP 200 and `$.repositories[0].repositoryUri` == `<emulator-host>:<emulator-port>/<repositoryName>` — a bare socket address with none of the required labels and with a port.

The host, port, account id, region and the generated repository name in the quoted line are per-run values filling the template; the required labels and their order are the requirement. The path component (`/<repositoryName>`) is already correct — only the authority diverges.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateStack with a template that provisions an ECS cluster, a task role with no policies, two AWS::ECS::TaskDefinition revisions (one without and one with an ExecutionRoleArn), a zero-desired FARGATE AWS::ECS::Service, and an AWS::ECR::Repository with a lifecycle policy; wait for CREATE_COMPLETE and read its EcrRepositoryName output.
3. Call ECR DescribeRepositories with repositoryNames=[that name] and read `$.repositories[0].repositoryUri`.
4. Split it on the first '/':
   -> AWS: the authority is `<registryId>.dkr.ecr.<region>.<dns-suffix>` with no port, whose first label equals both `registryId` in the same body and the calling account; the path is the repository name.
   -> Emulator: the authority is the emulator's bare `<host>:<port>`, so neither the registry id, the `dkr`/`ecr` labels nor the region can be recovered.
5. Attempt what the field documents — resolve the authority, `docker login`/`push` against it, or derive an ECS task-definition image from it: none is possible.
6. Re-replay check ecr__ecs__iam.e2e-ecracc-ecs-services-ecr-access-check-lifecycle to confirm the fix.
