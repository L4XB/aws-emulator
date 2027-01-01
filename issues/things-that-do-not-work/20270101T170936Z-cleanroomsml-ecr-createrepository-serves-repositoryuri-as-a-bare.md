Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml.association-max-artifact-size-outside-range-rejected cleanroomsml.association-unknown-metrics-noise-level-rejected cleanroomsml.configured-model-algorithm-missing-image-tag-rejected cleanroomsml.inference-job-accept-type-with-line-feed-rejected cleanroomsml.inference-job-environment-over-sixteen-entries-rejected
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml.association-max-artifact-size-outside-range-rejected|_shaped#6|AssertionError|assert isinstance(value, str) and re.fullmatch(pattern, value), (
Issue-Key: cleanroomsml.association-unknown-metrics-noise-level-rejected|_shaped#5|AssertionError|assert isinstance(value, str) and re.fullmatch(pattern, value), (
Issue-Key: cleanroomsml.configured-model-algorithm-missing-image-tag-rejected|_shaped#4|AssertionError|assert isinstance(value, str) and re.fullmatch(pattern, value), (
Issue-Key: cleanroomsml.inference-job-accept-type-with-line-feed-rejected|_shaped#6|AssertionError|assert isinstance(value, str) and re.fullmatch(pattern, value), (
Issue-Key: cleanroomsml.inference-job-environment-over-sixteen-entries-rejected|_shaped#6|AssertionError|assert isinstance(value, str) and re.fullmatch(pattern, value), (
Issue-Finder-Service: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Commit: 783b18203db32d74abe2b856166ab83770b38df1

# cleanroomsml: ECR CreateRepository serves repositoryUri as a bare <host>:<port>/<name>, so every Clean Rooms ML check that builds a training image URI is blocked before it reaches the API under test

> _Note: this issue was identified against the code base at commit `783b18203db32d74abe2b856166ab83770b38df1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
Cause 1 of 1: the repositoryUri that ECR CreateRepository returns to the Clean Rooms ML checks carries no registry authority at all — it is the emulator's bare listening address.

AWS: Smithy ecr Repository$repositoryUri — "The URI for the repository. You can use this URI for container image push and pull operations." That URI is an ECR registry-qualified name: the registry authority for the serving account and region, `<registryId>.dkr.ecr.<region>.<domain>`, followed by `/<repositoryName>` (the companion member AuthorizationData$proxyEndpoint is documented as `https://aws_account_id.dkr.ecr.region.amazonaws.com`, i.e. the same registry authority). The fixed part of the form is the `<accountId>.dkr.ecr.<region>.` prefix and the `/<repositoryName>` suffix; the domain suffix and an optional `:<port>` are environment values, and the account id, region and repository name are taken from the caller's account/region and from the CreateRepository request. Clean Rooms ML then consumes that URI as ContainerConfig$imageUri (`<repositoryUri>:<tag>`), which is what makes the registry authority part of the contract rather than cosmetic.

Emulator: CreateRepository answers 200 with a repositoryUri whose authority is the emulator's own socket and nothing else — the replay shows `127.0.0.1:<port>/sim2real-crml-img-…` (46 characters in four of the five checks). There is no `<accountId>.dkr.ecr.<region>.` segment, so the URI names no registry, no account and no region. The same emulator run also announces a *different* bare authority from GetAuthorizationToken.proxyEndpoint (`127.0.0.1:44335` vs the repository's `127.0.0.1:42837`), so the two derivations still disagree as well.

Why: a client that does what AWS documents — take repositoryUri, append `:<tag>`, and hand it to a service that must pull the image (here CreateConfiguredModelAlgorithm's trainingContainerConfig.imageUri / inference container config) — passes a value that identifies no ECR registry, account or region. Nothing downstream can resolve which registry or account holds the image, and any caller that parses the URI for its registryId or region (to build an ecr:… resource ARN, to size the 255-character imageUri bound, or to decide which registry to log in to) gets the wrong answer. In this suite the wrong URI aborts five Clean Rooms ML checks at setup, so the operations they actually target (CreateConfiguredModelAlgorithmAssociation's maxArtifactSize range, its metrics noiseLevel enum, the missing-image-tag refusal, StartTrainedModelInferenceJob's acceptType line-feed refusal and its 16-entry environment bound) are never exercised at all.

Fix: the ECR registry-authority derivation used when serializing Repository$repositoryUri in the CreateRepository handler (and the shared helper that must also feed DescribeRepositories and GetAuthorizationToken.proxyEndpoint) — it must render one authority of the form `<serving account id>.dkr.ecr.<region>.<configured domain>[:<port>]` for the account and region serving the request, then append `/<repositoryName>`.

Related open issues that do NOT cover these checks (none of them carries any of the five replay keys below, and the suite marked none of these checks as owned): 20270101T084947Z-ecr-ecs-logs-createrepository-serves-repository-repositoryuri-as.md, 20261225T043740Z-ecr-describerepositories-serves-repository-repositoryuri-as-the-emulator--r3.md, 20261225T035928Z-ecr-ecs-iam-the-repository-uri-resolved-from.md and, for the proxyEndpoint-vs-repositoryUri disagreement, 20261229T195936Z-cleanroomsml-the-ecr-registry-announced-by-getauthorizationtoken-proxyendpoint.md (filed when repositoryUri still had a `…dkr.ecr…` authority; it now has none).

Traces: cleanroomsml.association-max-artifact-size-outside-range-rejected, cleanroomsml.association-unknown-metrics-noise-level-rejected, cleanroomsml.configured-model-algorithm-missing-image-tag-rejected, cleanroomsml.inference-job-accept-type-with-line-feed-rejected, cleanroomsml.inference-job-environment-over-sixteen-entries-rejected.

## Evidence
All five checks call `ecr.create_repository(repositoryName=<lowercased unique name>)` and assert the returned `repository.repositoryUri` has its documented form:

  _shaped(repo_uri, rf"{ctx.account}\.dkr\.ecr\.{re.escape(ctx.region)}\.[a-z0-9.-]+(:[0-9]+)?/{re.escape(repo)}", "the repository URI")

expected: `<account>.dkr.ecr.<region>.<domain>[:<port>]/<repositoryName>` — note the pattern already tolerates any domain suffix and any port, so only the `<account>.dkr.ecr.<region>.` registry prefix is being required.
actual:   a bare `<emulator-host>:<emulator-port>/<repositoryName>`, e.g. `127.0.0.1:42837/sim2real-crml-img-…`, producing

  AssertionError: the repository URI does not have its documented form: 46 characters

in cleanroomsml.association-max-artifact-size-outside-range-rejected, cleanroomsml.association-unknown-metrics-noise-level-rejected, cleanroomsml.configured-model-algorithm-missing-image-tag-rejected, cleanroomsml.inference-job-accept-type-with-line-feed-rejected and cleanroomsml.inference-job-environment-over-sixteen-entries-rejected (identical message and identical assertion site in each).

The same run's GetAuthorizationToken announced authority `127.0.0.1:44335` while the repository reported `127.0.0.1:42837`, i.e. the two registry derivations are both unqualified and do not even agree with each other. (The concrete host and port are per-run values and are not the requirement; the missing `<account>.dkr.ecr.<region>.` authority is.)

## Steps to Reproduce
Against the emulator endpoint, in the suite's account/region:
1. `ecr.create_repository(repositoryName='sim2real-crml-img-test')` and read `repository.repositoryUri`.
2. Observe it is `<emulator-host>:<emulator-port>/sim2real-crml-img-test` with no `<accountId>.dkr.ecr.<region>.` authority; AWS returns `<accountId>.dkr.ecr.<region>.<domain>/sim2real-crml-img-test`.
3. `ecr.get_authorization_token()` and compare the authority of `authorizationData[0].proxyEndpoint` with the authority in step 1 — they differ (different port), where AWS serves one registry authority for both.
4. Re-replay cleanroomsml.association-max-artifact-size-outside-range-rejected, cleanroomsml.association-unknown-metrics-noise-level-rejected, cleanroomsml.configured-model-algorithm-missing-image-tag-rejected, cleanroomsml.inference-job-accept-type-with-line-feed-rejected and cleanroomsml.inference-job-environment-over-sixteen-entries-rejected; each aborts in its `_algorithm_source`/`_source` helper before any Clean Rooms ML operation is exercised.
