Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ecr__ecs.deploy-cfn-ecr-repository-policy-restricts-cross-account-pull-rejected
Issue-Key: cloudwatch__ecr__ecs.deploy-cfn-ecr-repository-policy-restricts-cross-account-pull-rejected|run#20|AssertionError|assert (labels[:4] == [account_id, "dkr", "ecr", ctx.region] and len(labels) > 4
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113
Issue-Commit: 0cbc1017944499eeaeac5d02cd63eae8e46e1273

# cloudwatch__ecr__ecs: a CFN-deployed ECS task definition reads back with containerDefinitions[].image rewritten to the emulator's bare host:port, losing the <account>.dkr.ecr.<region> registry authority

> _Note: this issue was identified against the code base at commit `0cbc1017944499eeaeac5d02cd63eae8e46e1273`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTaskDefinition

## Description
Cause 1 of 1: The container image string a client supplies in an AWS::ECS::TaskDefinition is not preserved. The template declares the image with Fn::Sub as "${AWS::AccountId}.dkr.ecr.${AWS::Region}.amazonaws.com/<repo>:latest"; after the stack reaches CREATE_COMPLETE, DescribeTaskDefinition returns an image whose authority is the emulator's listening address (bare host:port) with no registry labels at all. Failing check: cloudwatch__ecr__ecs.deploy-cfn-ecr-repository-policy-restricts-cross-account-pull-rejected.

AWS: Smithy (ECS, ContainerDefinition.image) — "The image used to start a container. This string is passed directly to the Docker daemon... Images in Amazon ECR repositories can be specified by either using the full registry/repository:tag or registry/repository@digest. For example, 012345678910.dkr.ecr.<region-name>.amazonaws.com/<repository-name>:latest". ECS stores the image string verbatim and RegisterTaskDefinition/DescribeTaskDefinition echo it unchanged; CloudFormation resolves Fn::Sub's ${AWS::AccountId}/${AWS::Region} pseudo-parameters into that string and passes the rest through literally. So the read-back image's authority must be <registryId>.dkr.ecr.<region>.<registry-domain> — the first four dot-labels are the account id, "dkr", "ecr" and the region, followed by at least one more non-empty domain label — and the path must be the exact <repositoryName>:<tag> the template declared. The registry domain itself is the target deployment's (it need not be amazonaws.com), but the account/region labels and the path are requirements.

Emulator: the read-back image is the emulator's own endpoint: '127.0.0.1:41161/sim2real-xsvc-repo-41efdf250f0b:latest'. Host and port are per-run values and are not themselves the requirement; the defect is that the authority is the emulator's listening address instead of an ECR registry authority, so the account id, the literal "dkr" and "ecr" labels and the region label are all absent. Only the repository/tag path survived. Replay stops at that assertion ("expected task def image <account>.dkr.ecr.<region>.<domain>/<repo>:latest, got '<emulator host:port>/<repo>:latest'"), so the check's later ECR repository-policy assertions were never exercised by this run.

Why: a client that deploys a task definition and then reads it back cannot recover the registry it addressed. Deriving the registry id or region from the image (the standard way to pick the account to authenticate against, to call GetAuthorizationToken for, or to match against a repository ARN) yields the emulator's host and port; the image no longer parses as an ECR reference at all, and any cross-account/cross-region reasoning keyed off those labels is wrong. It also silently diverges from the template the client authored: the value stored is not the value declared.

Fix: the component that rewrites the image on the way in or out — ECS's RegisterTaskDefinition handler/its task-definition state (which must persist the image verbatim) and the CloudFormation AWS::ECS::TaskDefinition provisioner (which must pass the Fn::Sub-resolved string through unchanged), together with the shared ECR registry-address derivation that is substituting the emulator's listening host:port for the <registryId>.dkr.ecr.<region>.<domain> authority. The same substitution is reported for ECR's own repositoryUri in open issues 20261124T024116Z-ecr-repositoryuri-is-served-as-the-emulator-s.md and 20261211T124426Z-ecr-describerepositories-serves-repository-repositoryuri-as-the-emulator.md; neither covers this check, which is about ECS echoing a client-supplied image.

Traces: cloudwatch__ecr__ecs.deploy-cfn-ecr-repository-policy-restricts-cross-account-pull-rejected.

## Evidence
Check cloudwatch__ecr__ecs.deploy-cfn-ecr-repository-policy-restricts-cross-account-pull-rejected, verdict mismatch.

Template resource AWS::ECS::TaskDefinition, ContainerDefinitions[0].Image = {"Fn::Sub": "${AWS::AccountId}.dkr.ecr.${AWS::Region}.amazonaws.com/<repo>:latest"}. Stack deployed, then ecs.describe_task_definition(taskDefinition=<family>).

Expected (AWS): taskDefinition.containerDefinitions[0].image with authority <account-id>.dkr.ecr.<region>.<domain> (labels[:4] == [accountId, "dkr", "ecr", region], at least one further non-empty label) and path "<repositoryName>:latest".

Actual (emulator): '127.0.0.1:41161/sim2real-xsvc-repo-41efdf250f0b:latest' — the emulator's listening host:port as authority, no registry labels.

AssertionError: expected task def image 000000000000.dkr.ecr.us-west-2.<domain>/sim2real-xsvc-repo-41efdf250f0b:latest, got '127.0.0.1:41161/sim2real-xsvc-repo-41efdf250f0b:latest'
(the account id, region, repo name, host and port above are this run's values filling the template, not the requirement).

## Steps to Reproduce
1. CreateStack with a template containing an AWS::ECR::Repository (RepositoryName <repo>) and an AWS::ECS::TaskDefinition that DependsOn it, whose ContainerDefinitions[0].Image is {"Fn::Sub": "${AWS::AccountId}.dkr.ecr.${AWS::Region}.amazonaws.com/<repo>:latest"}.
2. Wait for CREATE_COMPLETE.
3. Call ecs:DescribeTaskDefinition with taskDefinition=<family>.
4. Inspect taskDefinition.containerDefinitions[0].image: on AWS the authority is <accountId>.dkr.ecr.<region>.<domain> and the path is <repo>:latest; the emulator returns its own host:port as the authority.
