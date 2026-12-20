Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository|run#14|AssertionError|assert put.status_code == 201, f"pushing manifest v1 answered {put.status_code}: {put.text[:300]!r}"
Issue-Key: ecr|PutImage|ImageTagAlreadyExistsException
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e

# ecr: repository-creation-template checks blocked — registry v2 manifest PUT answers 405 UNSUPPORTED, and IMMUTABLE is applied retroactively to a pull-through-cache-origin tag (2 net-new causes)

> _Note: this issue was identified against the code base at commit `5a09ffd6cc89dc277b69dd7f2278a5d86c73c64e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutImage

## Description
Two independent root causes in the ECR emulator, both surfaced by the repository-creation-template behavioral group. Each must be closed before this issue is submitted.

Cause 1 of 2: a registry v2 manifest PUT that would create a repository from a CREATE_ON_PUSH RepositoryCreationTemplate answers HTTP 405 UNSUPPORTED.
AWS: PUT /v2/<name>/manifests/<reference> on the ECR registry endpoint (the endpoint GetAuthorizationToken returns as proxyEndpoint, OCI distribution spec v1.1, which ECR implements) stores the submitted manifest and answers 201 Created with a Docker-Content-Digest header whose value is the sha256 of the submitted bytes. When the pushed-to name matches the prefix of a RepositoryCreationTemplate whose appliedFor contains CREATE_ON_PUSH, ECR creates the repository as part of that push and applies the template's settings to it (Smithy: CreateRepositoryCreationTemplate with appliedFor=[CREATE_ON_PUSH], imageTagMutability=IMMUTABLE_WITH_EXCLUSION and imageTagMutabilityExclusionFilters; the AWS-API analogue of the manifest PUT is PutImage, whose response carries image.imageId.imageDigest). Reference: https://docs.aws.amazon.com/AmazonECR/latest/userguide/repository-creation-templates.html
Emulator: the blob uploads into the not-yet-existing name are accepted (POST /v2/<name>/blobs/uploads/ -> 202, PUT of the whole blob -> 201), but the manifest PUT answers 405 with the body {"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]} — fixed text, no variable part. Status, code and message all diverge: AWS answers 201 Created with no error body at all.
Why: a client cannot push an image through the registry endpoint, so the whole CREATE_ON_PUSH template path is unreachable — no repository is auto-created, and none of the template's tag-mutability settings (IMMUTABLE_WITH_EXCLUSION plus its exclusion filters) can ever be observed on a pushed-to repository. docker push / buildx / skopeo / crane cannot publish at all.
Fix: the registry v2 manifest handler (PUT by reference) and its manifest store, plus the create-on-push branch that must consult the matching RepositoryCreationTemplate when the name does not yet exist.
NOTE: open issue 20261217T001232Z-ecr-the-oci-distribution-registry-v2-endpoint-refuses.md describes the same 405 UNSUPPORTED manifest PUT as its Cause 1, but does NOT carry this check's replay key, so this check is not covered by it; closing that issue's Cause 1 should be verified against this check too, and this cause additionally requires the create-on-push template application that no check in that issue exercises.
Traces: ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository.

Cause 2 of 2: PutImage refuses the FIRST explicit overwrite of a pull-through-cache-origin tag in an IMMUTABLE repository.
AWS: image tag immutability is not retroactive to the tag ECR itself wrote while populating a pull-through cache. In a repository ECR auto-created for a pull-through cache rule under a RepositoryCreationTemplate with imageTagMutability=IMMUTABLE, the first PutImage that aims a different manifest at the cache-populated tag is ACCEPTED and its response echoes image.imageId.imageDigest = the sha256 of the submitted imageManifest; only a SECOND explicit overwrite of that now customer-owned tag is refused, with ImageTagAlreadyExistsException (Smithy: PutImage error ImageTagAlreadyExistsException, errorKind client, HTTP 400). Setting immutability on a pull-through-cache repository is documented to stop ECR refreshing the tag, which is exactly why the customer's first write takes hold.
Emulator: the FIRST explicit PutImage against that tag is refused with HTTP 400 ImageTagAlreadyExistsException and the message "The image tag '<imageTag>' already exists in the '<repositoryName>' repository and cannot be overwritten because the tag is immutable." — the fixed text of that message is correct and its variable parts (the tag from the request's imageTag, the repository from repositoryName) are filled correctly, but the refusal itself is wrong at this step: AWS answers 200 with the Image. The emulator is applying immutability to a tag it wrote itself during cache population instead of treating cache-origin tags as not-yet-customer-owned.
Why: a caller that legitimately replaces a cached upstream tag with its own build — the documented way to pin a cached image — is locked out of its own repository and sees a refusal AWS never issues; the positive control (the second overwrite genuinely being refused) is also unobservable, so a client cannot tell immutability enforcement from a blanket refusal.
Fix: PutImage's tag-immutability check in the ECR handler/state — the per-tag record must distinguish a tag written by the pull-through-cache sync from one written by a customer PutImage, and only enforce IMMUTABLE/IMMUTABLE_WITH_EXCLUSION against the latter.
Traces: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository.

## Evidence
Cause 1: ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository — AssertionError: pushing manifest v1 answered 405: '{"errors":[{"code":"UNSUPPORTED","message":"the operation is unsupported"}]}'. Expected: 201 Created with Docker-Content-Digest equal to the sha256 of the submitted manifest bytes, and the repository the push created described with imageTagMutability IMMUTABLE_WITH_EXCLUSION and the template's imageTagMutabilityExclusionFilters.

Cause 2: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository — botocore.errorfactory.ImageTagAlreadyExistsException: An error occurred (ImageTagAlreadyExistsException) when calling the PutImage operation: The image tag '<cached tag>' already exists in the '<templated-prefix>/docker/library/alpine' repository and cannot be overwritten because the tag is immutable. This was raised on the FIRST explicit PutImage against the cache-origin tag (step 4a), which AWS accepts, returning image.imageId.imageDigest = the digest of the pushed manifest. The emulator therefore never reaches step 4b, where the SAME refusal (code, status 400 and that exact message template) is the required answer.

## Steps to Reproduce
Build and boot the emulator, then replay the behavioral suite.

Cause 1: CreateRepositoryCreationTemplate(prefix=<p>, appliedFor=["CREATE_ON_PUSH"], imageTagMutability="IMMUTABLE_WITH_EXCLUSION", imageTagMutabilityExclusionFilters=[{filterType: WILDCARD, filter: "snap-*"}]). Get a Basic credential from GetAuthorizationToken and, against <p>/app (which does not exist yet), POST /v2/<p>/app/blobs/uploads/ and PUT each blob (both are accepted), then PUT /v2/<p>/app/manifests/v1 with a docker manifest v2 body -> observe 405 UNSUPPORTED instead of 201 Created with Docker-Content-Digest; DescribeRepositories on <p>/app should then show the template's IMMUTABLE_WITH_EXCLUSION and its exclusion filters.

Cause 2: CreateRepositoryCreationTemplate(prefix=<p>, appliedFor=["PULL_THROUGH_CACHE"], imageTagMutability="IMMUTABLE", plus a lifecyclePolicy and repositoryPolicy), CreatePullThroughCacheRule(ecrRepositoryPrefix=<p>, upstreamRegistryUrl="public.ecr.aws", upstreamRegistry="ecr-public"), then GET /v2/<p>/docker/library/alpine/manifests/<upstream tag> to populate the cache. Build a different manifest locally (InitiateLayerUpload / UploadLayerPart / CompleteLayerUpload for a layer and a config blob) and call PutImage(repositoryName=<p>/docker/library/alpine, imageManifest=<the rival manifest>, imageTag=<the same upstream tag>) -> the emulator refuses with ImageTagAlreadyExistsException; AWS accepts this first overwrite and only refuses a second one.
