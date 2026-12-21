Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr.deploy-ecr-pull-through-cache-rule-duplicate-prefix-rejected
Issue-Key: cloudformation__ecr.deploy-ecr-pull-through-cache-rule-duplicate-prefix-rejected|run#26|AssertionError|assert resources == [], (
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: eb0a2f3eaf0f609a4b34653a099fcd687f49721c

# cloudformation__ecr: a CreateStack rejected by pre-deployment NAME_CONFLICT_VALIDATION still provisions the resource, so ListStackResources reports a DELETE_COMPLETE AWS::ECR::PullThroughCacheRule for a stack that never deployed

> _Note: this issue was identified against the code base at commit `eb0a2f3eaf0f609a4b34653a099fcd687f49721c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListStackResources

## Description
One net-new root cause in CloudFormation's create path for a stack that pre-deployment validation rejects.

Cause 1 of 1: a stack whose only resource fails pre-deployment name-conflict validation is nevertheless provisioned and then torn down, so its resource list is not empty.

AWS: when a CreateStack template declares an AWS::ECR::PullThroughCacheRule whose EcrRepositoryPrefix is already registered, CloudFormation fails the stack in its pre-deployment validation phase: the stack reaches ROLLBACK_COMPLETE, the stack-level CREATE_FAILED event carries the fixed reason "Validation failed with 1 error(s). Call DescribeEvents to retrieve the full list of issues with resource and property details, resolve each error, then retry the operation." (the count is the number of failed resources), and DescribeEvents yields one EventType=VALIDATION_ERROR row with ValidationName NAME_CONFLICT_VALIDATION, ValidationStatus FAILED, ValidationFailureMode FAIL, ValidationPath '/Resources/<logical id>' and ValidationStatusReason "Resource of type '<resource type>' with identifier '<the conflicting primary identifier>' already exists." Because the refusal happens BEFORE the provisioning phase, no resource is ever created: ListStackResources on that stack returns StackResourceSummaries = [] (Smithy: ListStackResources output member StackResourceSummaries is a list, paginated by NextToken, with no modeled error — an empty list is a valid, complete answer). Recorded behavior only for the emptiness itself; the recording shows every page of StackResourceSummaries empty for the rejected stack.

Emulator: the emulator does produce the ROLLBACK_COMPLETE status, the stack-level CREATE_FAILED reason and the NAME_CONFLICT_VALIDATION row correctly, but it ALSO ran the provisioning phase. ListStackResources for the rejected stack returns one summary: LogicalResourceId '<logical id>', ResourceType 'AWS::ECR::PullThroughCacheRule', ResourceStatus 'DELETE_COMPLETE', with a PhysicalResourceId equal to the already-taken repository prefix — i.e. the resource was created and then deleted during rollback rather than never being attempted.

Why: a client that inspects a rejected stack's resources to decide what, if anything, was touched sees a resource (with an allocated physical id) that AWS says was never provisioned, so idempotent retry/cleanup logic concludes the registry was mutated. Worse, because the conflicting resource really was provisioned and then deleted, the pre-existing rule that the validation exists to protect is exercised by a create/delete cycle on its own identifier.

Fix: the CloudFormation CreateStack pipeline — the pre-deployment validation phase (NAME_CONFLICT_VALIDATION) must short-circuit before the provisioning phase and record no resource for the stack, so ListStackResources/DescribeStackResources report no summaries for it.

Traces: cloudformation__ecr.deploy-ecr-pull-through-cache-rule-duplicate-prefix-rejected. Note: the open issue 20261109T141609Z-cloudformation-ecr-8-net-new-causes-two-aws.md lists this same check id, but its recorded key is the earlier DescribePullThroughCacheRules failure (its cause 6); the replay now gets past that point and the suite does not report this check as owned, so this remaining divergence is filed separately.

## Evidence
Replay of the behavioral suite (service cloudformation__ecr, 6/12 passed), check deploy-ecr-pull-through-cache-rule-duplicate-prefix-rejected [mismatch]:

The check's earlier assertions all held — the duplicate stack reached ROLLBACK_COMPLETE, the stack-level CREATE_FAILED reason matched 'Validation failed with 1 error(s). Call DescribeEvents to retrieve the full list of issues with resource and property details, resolve each error, then retry the operation.', the VALIDATION_ERROR event types were ['AWS::ECR::PullThroughCacheRule'] and the validation row matched ('Rule', 'NAME_CONFLICT_VALIDATION', 'FAILED', 'FAIL', "Resource of type 'AWS::ECR::PullThroughCacheRule' with identifier '<prefix>' already exists.", '/Resources/Rule').

It failed on the next assertion:

  assert resources == [], (
      f"a stack rejected before provisioning must report no resources, got {resources!r}"
  )
  AssertionError: a stack rejected before provisioning must report no resources, got
  [{'LogicalResourceId': 'Rule', 'PhysicalResourceId': '<the taken prefix>',
    'ResourceType': 'AWS::ECR::PullThroughCacheRule',
    'LastUpdatedTimestamp': <timestamp>, 'ResourceStatus': 'DELETE_COMPLETE',
    'DriftInformation': {'StackResourceDriftStatus': 'NOT_CHECKED'}}]

Expected: ListStackResources(StackName=<rejected stack id>) -> StackResourceSummaries == [] across every page.
Actual:   one StackResourceSummary in ResourceStatus DELETE_COMPLETE with a physical id allocated for the conflicting prefix.
(The prefix, stack name/id and timestamp above are per-run values that fill the template; the requirement is the empty list.)

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. CreateStack a template whose single resource is an AWS::ECR::PullThroughCacheRule with EcrRepositoryPrefix=<free prefix> and UpstreamRegistryUrl=public.ecr.aws; wait for CREATE_COMPLETE.
3. CreateStack a second stack with the identical template, reusing the SAME EcrRepositoryPrefix, and wait for the terminal status (ROLLBACK_COMPLETE).
4. Call ListStackResources (all pages) with StackName set to the second stack's StackId.
5. Observe one StackResourceSummary for logical id 'Rule' in ResourceStatus DELETE_COMPLETE; AWS returns an empty StackResourceSummaries list because the stack was rejected before provisioning.
6. Re-replay cloudformation__ecr.deploy-ecr-pull-through-cache-rule-duplicate-prefix-rejected to confirm the fix.
