Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: codebuild__codepipeline__ecr.ecr-repository-policy-denies-codebuild-role-blocks-pull
Issue-Key: codebuild__codepipeline__ecr.ecr-repository-policy-denies-codebuild-role-blocks-pull|_wait_for_build#19|Timeout|time.sleep(interval_s)
Issue-Commit: 3ef6575a694a719903c8ed4358578b493cc1b7ad

# codebuild__codepipeline__ecr: a CodeBuild build started for an ECR push/pull never reaches a terminal buildStatus, so the ECR repository-policy Deny enforcement is never graded

> _Note: this issue was identified against the code base at commit `3ef6575a694a719903c8ed4358578b493cc1b7ad`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartBuild

## Description
One net-new root cause in the `codebuild__codepipeline__ecr` suite. The remaining failures of this suite are marked OWNED/ALREADY FILED and were skipped; this check is NOT owned — its recorded replay key in the related issue below is an AssertionError on `setup_build["buildStatus"] == "SUCCEEDED"` at run#8, whereas the build now never answers a terminal status at all and the check dies on its 60 s cap, so no filed issue carries this failure.

Cause 1 of 1: a build started with StartBuild stays IN_PROGRESS indefinitely, so every poll of BatchGetBuilds for a terminal status exhausts the budget and the repository-policy authorization differential behind it is unreachable.

AWS: StartBuild returns build.id and the build then advances through the modeled phases and settles on a terminal status. Smithy: codebuild StatusType = SUCCEEDED | FAILED | FAULT | TIMED_OUT | IN_PROGRESS | STOPPED; BuildPhaseType = SUBMITTED, QUEUED, PROVISIONING, DOWNLOAD_SOURCE, INSTALL, PRE_BUILD, BUILD, POST_BUILD, UPLOAD_ARTIFACTS, FINALIZING, COMPLETED. A build whose buildspec commands all exit 0 ends SUCCEEDED; one whose command exits non-zero (here: `docker pull` refused by the ECR repository policy) ends FAILED. IN_PROGRESS is a transient status, never a resting one. Downstream of that, AWS enforces the repository policy on the data plane: an explicit Deny of ecr:BatchGetImage / ecr:GetDownloadUrlForLayer for the build's role blocks the pull even though the role's identity policy allows it, so the `pull-verified` marker tag is never pushed and ECR DescribeImages answers ImageNotFoundException (Smithy: DescribeImages errors ImageNotFoundException, client error, HTTP 400) with the message whose fixed text is "The image with imageId {imageDigest:'<digest-or-null>', imageTag:'<requested-tag>'} does not exist within the repository with name '<repositoryName>' in the registry with id '<registryId>'" — the digest/tag come from the request's imageIds entry, the repository name from the request, the registry id from the caller's account. After DeleteRepositoryPolicy (Smithy: DeleteRepositoryPolicy, errors RepositoryPolicyNotFoundException/RepositoryNotFoundException) the identical build succeeds and the tag appears.

Emulator: the check never gets past its first wait. Replay output is `Error: Check timed out after 60.0s` while the check is inside its bounded BatchGetBuilds poll (`_wait_for_build`, 15 s interval) for the seed push build; no buildStatus other than IN_PROGRESS is ever observed, so no phase list, no SUCCEEDED/FAILED/FAULT verdict, and none of the three legs (deny-blocked pull, restored pull after DeleteRepositoryPolicy, allowed-repo positive control) is reached. Note this is a change in symptom from the state recorded in the related issue, where the same build answered FAULT at PROVISIONING promptly: the build now hangs instead of faulting, which is strictly less observable (a client cannot even see the infrastructure fault).

Why: a client that starts a build and waits for it — the only way to use CodeBuild — hangs forever rather than receiving a terminal status, so neither the success nor the failure branch of any CI script can ever be taken. Because the build never runs, the ECR repository-policy Deny is never exercised either: an operator cannot use the emulator to confirm that an explicit repository-policy Deny overrides an identity-policy Allow, nor that removing the Deny restores the pull.

Fix: the CodeBuild build state machine behind StartBuild and the phase/status state BatchGetBuilds reads back (the start_build handler and the build-status state in the CodeBuild service crate) must drive a started build to a terminal StatusType instead of leaving it IN_PROGRESS; and once builds execute, the ECR data-plane authorization path (BatchGetImage / GetDownloadUrlForLayer) must consult the repository policy stored by SetRepositoryPolicy so a Deny for the caller's role refuses the pull and DescribeImages then answers ImageNotFoundException for the never-pushed marker tag.

Related open issue, which does NOT cover this check's current failure: 20261022T172625Z-codebuild-codepipeline-ecr-ci-chain-pipeline-executions-never.md (its cause 2 records the FAULT-at-PROVISIONING signature and its replay key for this check is the run#8 AssertionError, not a timeout).

Traces: codebuild__codepipeline__ecr.ecr-repository-policy-denies-codebuild-role-blocks-pull.

## Evidence
Expected (AWS): StartBuild -> BatchGetBuilds eventually reports a terminal buildStatus (SUCCEEDED for the seed `docker build`/`docker push` buildspec; FAILED for the pull-and-verify buildspec once the repository policy Denies ecr:BatchGetImage/ecr:GetDownloadUrlForLayer for the build role), after which ECR DescribeImages(imageIds=[{imageTag:'pull-verified'}]) is refused ImageNotFoundException (HTTP 400) with message "The image with imageId {imageDigest:'null', imageTag:'pull-verified'} does not exist within the repository with name '<denied-repo>' in the registry with id '<account-id>'" (fixed text as quoted; the tag, repository name and registry id are taken from the request and the caller's account), and after DeleteRepositoryPolicy the identical build ends SUCCEEDED with 'pull-verified' present in imageDetails[0].imageTags.

Actual (emulator): `Error: Check timed out after 60.0s`. The check never leaves its first bounded BatchGetBuilds poll — the build's buildStatus remains IN_PROGRESS for the whole budget, so no terminal status, no phase transitions, and no DescribeImages assertion is ever reached. Failing check: codebuild__codepipeline__ecr.ecr-repository-policy-denies-codebuild-role-blocks-pull (verdict: mismatch).

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. ECR CreateRepository twice (a 'denied' and an 'allowed' repository); IAM CreateRole for codebuild.amazonaws.com with an inline policy allowing ecr:GetAuthorizationToken, ecr:BatchCheckLayerAvailability, ecr:InitiateLayerUpload, ecr:UploadLayerPart, ecr:CompleteLayerUpload, ecr:PutImage, ecr:BatchGetImage, ecr:GetDownloadUrlForLayer on *.
3. CodeBuild CreateProject with source type NO_SOURCE, privilegedMode true, and a buildspec that logs in to ECR and does `docker build` + `docker push $REPO_URI:base`.
4. StartBuild (environmentVariablesOverride REPO_URI=<repository uri>) and poll BatchGetBuilds for a non-IN_PROGRESS buildStatus — observe it never settles (the suite's 60 s cap fires).
5. (Unreachable today) SetRepositoryPolicy on the denied repository with an explicit Deny of ecr:BatchGetImage/ecr:GetDownloadUrlForLayer for the role ARN, StartBuild with the pull-and-verify buildspecOverride, expect buildStatus FAILED and DescribeImages(imageTag='pull-verified') refused ImageNotFoundException; then DeleteRepositoryPolicy and expect the identical build to end SUCCEEDED with the marker tag present.

Or simply replay: codebuild__codepipeline__ecr.ecr-repository-policy-denies-codebuild-role-blocks-pull
