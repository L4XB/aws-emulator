Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__iam.deploy-ecr-pull-time-update-exclusion-duplicate-principal-rejected
Issue-Key: cloudformation__ecr__iam.deploy-ecr-pull-time-update-exclusion-duplicate-principal-rejected|run#29|AssertionError|assert resources == [], (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.iam#AWSIdentityManagementV20100508
Issue-Commit: eb0a2f3eaf0f609a4b34653a099fcd687f49721c

# cloudformation__ecr__iam: a CreateStack rejected by pre-deployment NAME_CONFLICT_VALIDATION still provisions the resource, so ListStackResources reports a DELETE_COMPLETE AWS::ECR::PullTimeUpdateExclusion for a stack that never deployed

> _Note: this issue was identified against the code base at commit `eb0a2f3eaf0f609a4b34653a099fcd687f49721c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStackResources

## Description
One net-new root cause in CloudFormation's create path for a stack that pre-deployment validation rejects.

Cause 1 of 1: a stack whose only resource fails pre-deployment name-conflict validation is nevertheless provisioned and then torn down, so its resource list is not empty.

AWS: when a CreateStack template declares an AWS::ECR::PullTimeUpdateExclusion whose PrincipalArn is already excluded in the registry, CloudFormation fails the stack in its pre-deployment validation phase: the stack reaches ROLLBACK_COMPLETE, the stack-level CREATE_FAILED event carries the fixed reason "Validation failed with 1 error(s). Call DescribeEvents to retrieve the full list of issues with resource and property details, resolve each error, then retry the operation." (the count is the number of failed resources), and DescribeEvents yields one EventType=VALIDATION_ERROR row with ValidationName NAME_CONFLICT_VALIDATION, ValidationStatus FAILED, ValidationFailureMode FAIL, ValidationPath '/Resources/<logical id>' and ValidationStatusReason "Resource of type 'AWS::ECR::PullTimeUpdateExclusion' with identifier '<the already-excluded principal arn>' already exists." Because the refusal happens BEFORE the provisioning phase, no resource is ever created: ListStackResources on that stack returns StackResourceSummaries = [] (Smithy: ListStackResources output member StackResourceSummaries is a list, paginated by NextToken, with no modeled error — an empty list is a valid, complete answer). Recorded behavior only for the emptiness itself; the recording shows every page of StackResourceSummaries empty for the rejected stack.

Emulator: the emulator does produce the ROLLBACK_COMPLETE status, the stack-level CREATE_FAILED reason and the NAME_CONFLICT_VALIDATION row correctly, but it ALSO ran the provisioning phase. ListStackResources for the rejected stack returns one summary: LogicalResourceId '<logical id>', ResourceType 'AWS::ECR::PullTimeUpdateExclusion', ResourceStatus 'DELETE_COMPLETE' (and no PhysicalResourceId) — i.e. the resource was attempted and then deleted during rollback rather than never being attempted.

Why: a client that inspects a rejected stack's resources to decide what, if anything, was touched sees a resource AWS says was never provisioned, so idempotent retry/cleanup logic concludes the registry was mutated; and because the duplicate exclusion is really created and then deleted, the pre-existing exclusion that the validation exists to protect is exercised by a create/delete cycle on its own identifier.

Fix: the CloudFormation CreateStack pipeline — the pre-deployment validation phase (NAME_CONFLICT_VALIDATION) must short-circuit before the provisioning phase and record no resource for the stack, so ListStackResources/DescribeStackResources report no summaries for it.

Traces: cloudformation__ecr__iam.deploy-ecr-pull-time-update-exclusion-duplicate-principal-rejected.

## Evidence
Replay of the behavioral suite (service cloudformation__ecr__iam, 0/1 passed), check deploy-ecr-pull-time-update-exclusion-duplicate-principal-rejected [mismatch]:

The check's earlier assertions all held — the control stack reached CREATE_COMPLETE with Ref of the exclusion equal to the role ARN, the duplicate stack reached ROLLBACK_COMPLETE, the stack-level CREATE_FAILED reason matched 'Validation failed with 1 error(s). Call DescribeEvents to retrieve the full list of issues with resource and property details, resolve each error, then retry the operation.', and the masked validation row matched ('Exclusion2', 'NAME_CONFLICT_VALIDATION', 'FAILED', 'FAIL', "Resource of type 'AWS::ECR::PullTimeUpdateExclusion' with identifier 'arn:<partition>:iam::<account>:role/<name>' already exists.", '/Resources/Exclusion2').

It failed on the next assertion:

  assert resources == [], (
      f"a stack rejected before provisioning must report no resources, got {resources!r}"
  )
  AssertionError: a stack rejected before provisioning must report no resources, got
  [{'LogicalResourceId': 'Exclusion2', 'ResourceType': 'AWS::ECR::PullTimeUpdateExclusion',
    'LastUpdatedTimestamp': <timestamp>, 'ResourceStatus': 'DELETE_COMPLETE',
    'DriftInformation': {'StackResourceDriftStatus': 'NOT_CHECKED'}}]

Expected: ListStackResources(StackName=<rejected stack id>) -> StackResourceSummaries == [] across every page.
Actual:   one StackResourceSummary in ResourceStatus DELETE_COMPLETE.
(The role name/ARN, account, stack id and timestamp above are per-run values that fill the template; the requirement is the empty list.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateStack (Capabilities=['CAPABILITY_IAM']) a template with an AWS::IAM::Role trusting ecr.amazonaws.com plus an AWS::ECR::PullTimeUpdateExclusion whose PrincipalArn is Fn::GetAtt Role.Arn; wait for CREATE_COMPLETE and read the role ARN from the stack Outputs.
3. CreateStack a second stack whose single resource is an AWS::ECR::PullTimeUpdateExclusion with PrincipalArn set to that SAME role ARN, and wait for the terminal status (ROLLBACK_COMPLETE).
4. Call ListStackResources (all pages) with StackName set to the second stack's StackId.
5. Observe one StackResourceSummary for logical id 'Exclusion2' in ResourceStatus DELETE_COMPLETE; AWS returns an empty StackResourceSummaries list because the stack was rejected before provisioning.
6. Re-replay cloudformation__ecr__iam.deploy-ecr-pull-time-update-exclusion-duplicate-principal-rejected to confirm the fix.
