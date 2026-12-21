Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ecr__ecs.e2e-ecsdeploy-service-deployment-failure-diagnosis-lifecycle ec2__ecr__ecs.ecsdeploy-task-definition-image-tags-missing-from-repo-rejected
Issue-Key: ec2__ecr__ecs|ListImages|RepositoryNotFoundException
Issue-Key: ec2__ecr__ecs.ecsdeploy-task-definition-image-tags-missing-from-repo-rejected|run#9|AssertionError|assert repos == {repo["repositoryName"]}, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 7fb661ffa5f1c580881e499c969f66d2a1256a67

# ec2__ecr__ecs: repositoryUri carries an extra <registryId>.dkr.ecr.<region> path segment, so the repository name a client derives from a container image URI is refused RepositoryNotFoundException

> _Note: this issue was identified against the code base at commit `7fb661ffa5f1c580881e499c969f66d2a1256a67`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateRepository

## Description
1 net-new root cause, surfacing on both failing checks of this service group. Neither failing check is marked ALREADY FILED or OWNED in the replay report, so no open issue carries either replay key.

Prior art, named so a fixer sees the lineage and does not re-break it: a long chain of issues marked fixed moved ECR's published repositoryUri from the emulator's bare host:port to its present form, among them 20261205T155244Z-ecr-ecs-logs-createrepository-answers-a-repositoryuri-that.md, 20261208T134304Z-ecr-describerepositories-still-serves-repositoryuri-as-the-emulator.md and 20261209T061539Z-codebuild-ecr-ecs-elbv2-logs-createrepository-publishes-repositoryuri--r2.md. Those fixes restored the registry's identifying labels and reachability; this issue is the remaining divergence in the same value, and is NOT a refusal regression of those operations (CreateRepository and DescribeRepositories still answer 200). The two other open issues on this service group, 20261206T234542Z-ec2-ecr-ecs-a-fargate-task-on-an-unpushed-ecr-tag.md and 20261207T053702Z-ec2-ecr-ecs-a-fargate-task-whose-image-tag-cannot-be.md, are about a Fargate task never settling on an unpullable tag; they do not carry these two check ids and these two checks fail earlier and deterministically, on the published URI itself.

Cause 1 of 1: the PATH of Repository.repositoryUri is not the repository's name alone — an extra registry-identity segment is written ahead of it, so a client that reads the URI the way AWS documents derives a repository name that ECR then refuses. Failing checks: ec2__ecr__ecs.e2e-ecsdeploy-service-deployment-failure-diagnosis-lifecycle, ec2__ecr__ecs.ecsdeploy-task-definition-image-tags-missing-from-repo-rejected.
AWS: Smithy (com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921): CreateRepository -> CreateRepositoryResponse.repository: Repository; Repository$repositoryUri is documented "The URI for the repository. You can use this URI for container image push and pull operations." AWS publishes that value as <registryId>.dkr.ecr.<region>.<dnsSuffix>/<repositoryName>: ONE authority, then a path that is EXACTLY the repository name. The fixed parts of the template are the '.dkr.ecr.' labels and the partition DNS suffix in the authority and the single-segment path; registryId, region and repositoryName are values taken from the account/region of the call and from the request. The consequence a client relies on, and the one both checks exercise, is that splitting the value on the FIRST '/' yields (registry, repositoryName) — so repositoryName == repositoryUri.split('/', 1)[1], and a tag appended to the URI is '<registry>/<repositoryName>:<tag>'. Smithy also states the name side: ListImages.repositoryName and DescribeImages.repositoryName are RepositoryName (len 2..256, pattern ^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$), and both model RepositoryNotFoundException (HTTP 400) for a name no repository in the registry carries.
Emulator: CreateRepository/DescribeRepositories answer 200 with repositoryUri = <emulator address>/<registryId>.dkr.ecr.<region>/<repositoryName> — the registry's identifying labels are written as the FIRST PATH SEGMENT instead of as the authority, so the path has two segments. A client splitting on the first '/' therefore derives the repository name '<registryId>.dkr.ecr.<region>/<repositoryName>' (recorded as '000000000000.dkr.ecr.us-west-2/sim2real-ecsdeploy-repo-ecc825190ec5' and '000000000000.dkr.ecr.us-west-2/sim2real-ecsdeploy-e2e-32b4565b357c-repository-88370843eb49'; the account id, region and repository name are per-run values, the extra segment is the defect). That derived name satisfies the RepositoryName pattern, so it is not refused as malformed — it is refused as absent: ListImages answers RepositoryNotFoundException "The repository with name '<derived name>' does not exist in the registry with id '<registryId>'", whose fixed text is "The repository with name '" ... "' does not exist in the registry with id '" ... "'" with the name taken from the request and the registry id from the account. In the second check the same derivation is simply compared and reported, with no call refused: "both images must resolve to '<repositoryName>'; derived ['<registryId>.dkr.ecr.<region>/<repositoryName>']".
Why: every ordinary consumer of an ECR image URI derives the repository from it by taking what follows the first '/': an ECS task definition's containerDefinitions[].image (here written by CloudFormation as ${Repository.RepositoryUri}:<tag>), a buildspec push target, `docker` reference parsing, and any diagnosis walk that goes image -> repository -> ListImages/DescribeImages/BatchGetImage. With a second path segment present, that derivation yields a name that does not exist, so a client that did exactly what the model documents gets a 400 RepositoryNotFoundException for a repository that is right there, and nothing can enumerate, describe or pull the images of a repository it was just handed the URI of. It also breaks the identity reading in the other direction: a client that reads the registry id and Region out of the authority finds the emulator's address there instead.
Fix: the ECR repositoryUri composition shared by every Repository serializer — services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/state/registry_address.rs (repository_path_prefix at line 330 joins the serving authority and registry_namespace at line 318 into the prefix; repository_uri at line 236 appends the repository name), fed from registry_socket::published_repository_prefix by crate::state::Repo::to_repository and reached from the CreateRepository handler at services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/src/ops/create_repository.rs lines 392-429. The requirement is that the path after the first '/' be exactly the repository name, so the registry identity has to travel in the authority (or in some place that is not the path), not as a leading path segment; whatever authority the emulator announces must stay one it is reached on, which is what the fixed issues above established — both properties have to hold at once.
Traces: ec2__ecr__ecs.e2e-ecsdeploy-service-deployment-failure-diagnosis-lifecycle (phase 2/4 solve, ListImages refused on the derived name), ec2__ecr__ecs.ecsdeploy-task-definition-image-tags-missing-from-repo-rejected (line 36, the derived-name assertion).

## Evidence
Behavioral replay (simparity-behavioral-aws-v1): service group ec2__ecr__ecs scored 6/8 (75%), 2 failed. Both failures cluster on the same published value.

[error] ec2__ecr__ecs.e2e-ecsdeploy-service-deployment-failure-diagnosis-lifecycle
  check_ec2__ecr__ecs_e2e_ecsdeploy_service_deployment_failure_diagnosis_lifecycle.py, line 170, in phase
  _PhaseError: [phase 2/4 solve] RepositoryNotFoundException: An error occurred (RepositoryNotFoundException) when calling the ListImages operation: The repository with name '000000000000.dkr.ecr.us-west-2/sim2real-ecsdeploy-e2e-32b4565b357c-repository-88370843eb49' does not exist in the registry with id '000000000000'
  (the check's _solve derives the repository from the task definition's first image: repo_name = first.split("/", 1)[1].rsplit(":", 1)[0]; the image was written by the stack as {"Fn::Sub": "${Repository.RepositoryUri}:latest"})

[mismatch] ec2__ecr__ecs.ecsdeploy-task-definition-image-tags-missing-from-repo-rejected
  check_ec2__ecr__ecs_ecsdeploy_task_definition_image_tags_missing_from_repo_rejected.py, line 36, in run
    assert repos == {repo["repositoryName"]}, ...
  AssertionError: both images must resolve to 'sim2real-ecsdeploy-repo-ecc825190ec5'; derived ['000000000000.dkr.ecr.us-west-2/sim2real-ecsdeploy-repo-ecc825190ec5']
  (the check builds its task definition straight from repo["repositoryUri"] returned by CreateRepository, then derives {i.split("/", 1)[1].rsplit(":", 1)[0] for i in images})

Expected (AWS): repositoryUri = <registryId>.dkr.ecr.<region>.<dnsSuffix>/<repositoryName>, i.e. repositoryUri.split('/', 1)[1] == repositoryName, so ListImages(repositoryName=<that>) answers 200 with imageIds (an empty list for an empty repository) and DescribeImages for an absent tag answers ImageNotFoundException rather than RepositoryNotFoundException.

Actual (emulator): repositoryUri = <emulator address>/<registryId>.dkr.ecr.<region>/<repositoryName>, so repositoryUri.split('/', 1)[1] == '<registryId>.dkr.ecr.<region>/<repositoryName>' and ListImages on that name answers HTTP 400 RepositoryNotFoundException "The repository with name '<derived name>' does not exist in the registry with id '<registryId>'".

Fixed vs variable: the requirement is the single-segment path (exactly the repository name) after the first '/', with the registry's '.dkr.ecr.' labels and the Region carried in the authority. The account id 000000000000, the Region us-west-2, the repository names sim2real-ecsdeploy-* and the emulator's host:port in the recorded values are per-run values from the request and the environment, not part of the requirement.

## Steps to Reproduce
1. Point an AWS client at the emulator in us-west-2 and call ecr:CreateRepository with a fresh repositoryName; read repository.repositoryUri from the 200 response.
   -> AWS: '<registryId>.dkr.ecr.us-west-2.amazonaws.com/<repositoryName>' (one '/').
   -> Emulator: '<emulator host:port>/<registryId>.dkr.ecr.us-west-2/<repositoryName>' (two '/').
2. Do what a container client and every image-URI consumer does: name = repositoryUri.split('/', 1)[1] (equivalently, register an ECS task definition whose containerDefinitions[].image is '<repositoryUri>:<tag>' and derive the repository back out of the described image).
   -> AWS: name == the repositoryName from step 1.
   -> Emulator: name == '<registryId>.dkr.ecr.us-west-2/<repositoryName>'.
3. Call ecr:ListImages(repositoryName=name) (or DescribeImages/BatchGetImage with the same name).
   -> AWS: 200, imageIds = [] for an empty repository.
   -> Emulator: HTTP 400 RepositoryNotFoundException "The repository with name '<registryId>.dkr.ecr.us-west-2/<repositoryName>' does not exist in the registry with id '<registryId>'".
4. Re-replay to confirm the fix: ec2__ecr__ecs.e2e-ecsdeploy-service-deployment-failure-diagnosis-lifecycle and ec2__ecr__ecs.ecsdeploy-task-definition-image-tags-missing-from-repo-rejected. Both must get past the repository derivation before the rest of their contracts (the frozen diagnosis trajectory; the per-tag ImageNotFoundException/BatchGetImage failure shapes) can be graded at all.
