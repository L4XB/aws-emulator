Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.batch-delete-cluster-nodes-partial-not-found
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: iam|AttachRolePolicy|NoSuchEntity
Issue-Commit: 5b74f6d418f73f0cabb652f23e0e8b45a975cee6

# sagemaker: the HyperPod cluster-node lifecycle check cannot start — IAM AttachRolePolicy answers 404 NoSuchEntity for the published AWS-managed policy arn:aws:iam::aws:policy/AmazonSageMakerClusterInstanceRolePolicy

> _Note: this issue was identified against the code base at commit `5b74f6d418f73f0cabb652f23e0e8b45a975cee6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AttachRolePolicy

## Description
REOPENS 20261130T194213Z-sagemaker-4-net-new-causes-cloudformation-deployed-sagemaker.md: its fix left the call refused. That issue's cause 1 required the emulator's IAM AWS-managed-policy catalog to contain "the published `aws`-namespace policies" and required AttachRolePolicy never to report a policy published in that namespace as NoSuchEntity. The catalog now resolves arn:aws:iam::aws:policy/AmazonSageMakerFullAccess (that attach succeeds in this replay), but the very next attach in the same role setup — arn:aws:iam::aws:policy/AmazonSageMakerClusterInstanceRolePolicy, the published policy AWS documents for a SageMaker HyperPod cluster instance group's ExecutionRole — is still refused 404 NoSuchEntity, so the same catalog gap remains for the rest of the namespace.

Cause 1 of 1: AttachRolePolicy refuses the published AWS-managed policy AmazonSageMakerClusterInstanceRolePolicy as a non-existent entity.

AWS: Smithy (iam) AttachRolePolicy takes RoleName (@required, roleNameType, @length 1-64, @pattern ^[\w+=,.@-]+$) and PolicyArn (@required, arnType, @length 20-2048); it answers HTTP 200 with an empty AttachRolePolicyResponse when the ARN names an existing, attachable policy. Its modeled errors are InvalidInputException (400/InvalidInput), LimitExceededException (409/LimitExceeded), NoSuchEntityException (404/NoSuchEntity), PolicyNotAttachableException (400/PolicyNotAttachable), UnmodifiableEntityException (400/UnmodifiableEntity) and ServiceFailureException (500). NoSuchEntity is reserved for a PolicyArn that resolves to NO policy; its message is `Policy <PolicyArn> does not exist or is not attachable.` — fixed text `Policy ` + ` does not exist or is not attachable.`, with the request's PolicyArn as the only variable part. AmazonSageMakerClusterInstanceRolePolicy IS published by AWS in the aws namespace at the root path (arn:<partition>:iam::aws:policy/AmazonSageMakerClusterInstanceRolePolicy, no /service-role/ segment) and is the policy AWS's HyperPod documentation attaches to a cluster instance group's ExecutionRole, so this attach answers 200 and the policy is then listed by ListAttachedRolePolicies.

Emulator: the attach is refused HTTP 404, error code NoSuchEntity, message `Policy arn:aws:iam::aws:policy/AmazonSageMakerClusterInstanceRolePolicy does not exist or is not attachable.` The ARN is correct, so the emulator's AWS-managed-policy catalog simply does not contain this entry and the attach path treats catalog-absence as entity-absence. The sibling attach of AmazonSageMakerFullAccess on the SAME role in the SAME loop succeeds, which isolates this to the catalog's contents rather than the attach path's resolution of the aws namespace as a whole.

Why: a client cannot build a SageMaker HyperPod cluster execution role the way AWS documents it. The refusal says the ARN does not exist when it does, pointing the user at a non-existent typo, and every scenario that must create a cluster first — the whole BatchAddClusterNodes / DescribeClusterNode / BatchDeleteClusterNodes node lifecycle, including its per-entry Failed/Successful partial-failure contract — is unreachable. No verdict is reached on any of it.

Fix: the IAM AWS-managed-policy catalog that the AttachRolePolicy handler resolves PolicyArn against — it must publish the aws-namespace SageMaker policies at their documented paths, including AmazonSageMakerClusterInstanceRolePolicy at the root path, so an attach of a published ARN is not classified NoSuchEntity. Related open issues report the identical catalog gap for other published policies (20261130T131047Z-cloudformation-customer-profiles-ecs-iot-iam-attachrolepolicy-answers-404-nosuchentity-for-the-published.md for AWSCloudFormationReadOnlyAccess) and the inverse over-permissive branch (20261127T173710Z-iam-five-refusals-the-control-plane-never-performs.md, cause 1: unknown aws-namespace ARNs accepted with 200); neither carries this check's replay key nor names this policy.

Traces: sagemaker.batch-delete-cluster-nodes-partial-not-found.

## Evidence
From one replay of simparity-behavioral-aws-v1 against the booted emulator; the check is listed under the service heading `### sagemaker`. Role names are per-run values, not requirements.

[error] sagemaker.batch-delete-cluster-nodes-partial-not-found
  botocore.errorfactory.NoSuchEntityException: An error occurred (NoSuchEntity) when calling the AttachRolePolicy operation: Policy arn:aws:iam::aws:policy/AmazonSageMakerClusterInstanceRolePolicy does not exist or is not attachable.

The check's role setup creates a role trusting sagemaker.amazonaws.com and then attaches, in order:
  1. arn:aws:iam::aws:policy/AmazonSageMakerFullAccess            -> HTTP 200 (succeeds against the emulator)
  2. arn:aws:iam::aws:policy/AmazonSageMakerClusterInstanceRolePolicy -> HTTP 404 NoSuchEntity (observed)

Expected (AWS): both attaches answer HTTP 200 with an empty body, and ListAttachedRolePolicies then lists both. NoSuchEntity with `Policy <PolicyArn> does not exist or is not attachable.` is correct ONLY for a PolicyArn naming no published/attachable policy.
Actual (emulator): HTTP 404, code NoSuchEntity, that message with the published ARN substituted.

Because the role is never fully provisioned, the check never reaches CreateCluster, BatchAddClusterNodes, or the assertions it exists for: BatchDeleteClusterNodes on [<real instance id>, <well-formed absent id>] must report the real id under `Successful` and the absent id under `Failed` with Code 'InstanceIdNotFound' and Message 'Node does not exist in the given cluster.', and the deleted node must afterwards fail DescribeClusterNode with ResourceNotFound / 'Specified cluster node not found'. Those remain unverified.

## Steps to Reproduce
Against the booted emulator with boto3 pointed at it:
1. iam.create_role(RoleName=<any>, AssumeRolePolicyDocument=<trust policy allowing sts:AssumeRole to Service sagemaker.amazonaws.com>).
2. iam.attach_role_policy(RoleName=<that role>, PolicyArn='arn:aws:iam::aws:policy/AmazonSageMakerFullAccess') — observed HTTP 200.
3. iam.attach_role_policy(RoleName=<that role>, PolicyArn='arn:aws:iam::aws:policy/AmazonSageMakerClusterInstanceRolePolicy').
   Expected: HTTP 200, empty body; iam.list_attached_role_policies then lists AmazonSageMakerClusterInstanceRolePolicy.
   Observed: HTTP 404, code NoSuchEntity, message 'Policy arn:aws:iam::aws:policy/AmazonSageMakerClusterInstanceRolePolicy does not exist or is not attachable.'
4. Replay sagemaker.batch-delete-cluster-nodes-partial-not-found; after the attach succeeds, confirm the check proceeds through CreateCluster (Slurm orchestrator, controller + worker instance groups using that ExecutionRole) to InService, BatchAddClusterNodes, and the BatchDeleteClusterNodes partial-failure assertions (Successful=[real id]; Failed=[{NodeId: <absent id>, Code: 'InstanceIdNotFound', Message: 'Node does not exist in the given cluster.'}]) and the follow-up DescribeClusterNode ResourceNotFound / 'Specified cluster node not found'.
