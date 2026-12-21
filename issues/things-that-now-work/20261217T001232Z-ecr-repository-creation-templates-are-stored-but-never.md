Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository|_registry_blob#12|Timeout|time.sleep(2)
Issue-Key: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository|run#31|AssertionError|assert templated_desc["imageTagMutability"] == "IMMUTABLE", (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 4006d7dcacfb4ca5e924232fcab17f937b5715f9

# ecr: repository creation templates are stored but never applied — a push under a CREATE_ON_PUSH prefix creates no repository, and a pull-through-cache repository ignores the matching template (2 net-new causes)

> _Note: this issue was identified against the code base at commit `4006d7dcacfb4ca5e924232fcab17f937b5715f9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepositoryCreationTemplate

## Description
Repository creation templates are accepted and read back, but nothing ever consumes them. Two independent causes; both must be closed before this issue is submitted.

Cause 1 of 2: a push to a missing repository under a CREATE_ON_PUSH template's prefix creates nothing.
AWS: a repository creation template whose appliedFor contains CREATE_ON_PUSH makes the first push to a non-existent repository under its prefix create that repository with the template's settings (imageTagMutability, exclusion filters, resourceTags, encryption, policies), then accept the push — through the registry (POST /v2/<prefix>/<name>/blobs/uploads/ answers 202) and through the API (InitiateLayerUpload answers an uploadId). Only a prefix with no matching CREATE_ON_PUSH template is refused RepositoryNotFoundException.
Emulator: the repository is never created. The registry answers 404 NAME_UNKNOWN to the upload POST and InitiateLayerUpload answers RepositoryNotFoundException, forever — the checks' propagation-retry loops exhaust their whole budget on that refusal and the check is killed at its cap, so no later assertion is ever reached.
Why: create-on-push, the entire point of a CREATE_ON_PUSH template, does not exist: a build that relies on `docker push <prefix>/<service>` to materialize its repository fails, and the template's tag-immutability/tag/encryption posture is never applied to anything.
Fix: the registry blob-upload-POST and InitiateLayerUpload handlers (resolve a missing repository name against the stored CREATE_ON_PUSH templates and create it from the matching template before refusing) plus the template-application component that stamps the new repository's settings and tags.
Traces: ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository (same cause filed for service ecr__iam from ecr__iam.create-on-push-template-role-tags-and-locks-the-repository-it-creates and ecr__iam.push-under-a-replication-only-template-prefix-rejected).

Cause 2 of 2: a repository created by a pull-through cache ignores the matching template.
AWS: when a pull through a cache rule creates the backing repository and a repository creation template whose appliedFor contains PULL_THROUGH_CACHE matches its prefix, the created repository carries the template's settings — a template authoring imageTagMutability IMMUTABLE yields an IMMUTABLE repository.
Emulator: the cache-created repository reports imageTagMutability MUTABLE; the template was stored (DescribeRepositoryCreationTemplates echoes it) but not applied.
Why: the cached repository is mutable where the account mandated immutability, so cached tags can be overwritten — a supply-chain guarantee the template was created to enforce is silently absent.
Fix: the pull-through-cache repository-creation path (apply the matching PULL_THROUGH_CACHE template before creating the repository).
Traces: ecr.repository-creation-template-applies-its-settings-to-a-pull-through-cache-repository.

## Evidence
Cause 1: ecr.creation-template-immutable-with-exclusion-shapes-a-create-on-push-repository — 'Error: Check timed out after 60.0s'; the check opens an upload with POST /v2/<prefix>/app/blobs/uploads/ in a loop that only retries while the answer is 404 with NAME_UNKNOWN, so the 60 s budget is consumed by that refusal and the assertion 'opening an upload to <repo> answered <status>' is never passed. The same prefix/push pattern through the API answers RepositoryNotFoundException (see the ecr__iam issue's evidence).
Cause 2: "the cache-created repository 'rct-t-<id>/docker/library/alpine' reports imageTagMutability 'MUTABLE'; the matching template authored 'IMMUTABLE', so the template was stored but not applied".

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. Cause 1: CreateRepositoryCreationTemplate(prefix=<p>, appliedFor=['CREATE_ON_PUSH'], imageTagMutability='IMMUTABLE_WITH_EXCLUSION', imageTagMutabilityExclusionFilters=[...]); then POST /v2/<p>/app/blobs/uploads/ with a GetAuthorizationToken Basic token -> 404 NAME_UNKNOWN (and InitiateLayerUpload(repositoryName='<p>/app') -> RepositoryNotFoundException) instead of a created repository and an opened session.
3. Cause 2: CreateRepositoryCreationTemplate(prefix=<p>, appliedFor=['PULL_THROUGH_CACHE'], imageTagMutability='IMMUTABLE'); create a pull-through cache rule under <p> and pull an image; DescribeRepositories on the created repository -> imageTagMutability MUTABLE.
