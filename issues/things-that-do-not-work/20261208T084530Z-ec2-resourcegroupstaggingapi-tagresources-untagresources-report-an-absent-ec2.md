Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__resourcegroupstaggingapi.tag-and-untag-resources-nonexistent-vpc-rejected-per-resource
Issue-Key: ec2__resourcegroupstaggingapi.tag-and-untag-resources-nonexistent-vpc-rejected-per-resource|run#14|AssertionError|assert tag_detail["ErrorCode"] == "InvalidID", (
Issue-Commit: 473cf914a0be243423acdf93bf38b57b15974d6c

# ec2__resourcegroupstaggingapi: TagResources/UntagResources report an absent EC2 VPC in FailedResourcesMap with EC2's native InvalidVpcID.NotFound code instead of InvalidID

> _Note: this issue was identified against the code base at commit `473cf914a0be243423acdf93bf38b57b15974d6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResources

## Description
Cause 1 of 1: the per-resource ErrorCode the Resource Groups Tagging API reports for an absent EC2 resource is EC2's front-door refusal code rather than the code EC2 returns on the tagging path.

AWS: Smithy (resourcegroupstaggingapi): TagResources (and UntagResources) answer 200 with FailedResourcesMap, a map of ResourceARN -> FailureInfo{StatusCode:int, ErrorCode:ErrorCode, ErrorMessage}. ErrorCode is documented as "InternalServiceException, InvalidParameterException, and any valid error code returned by the Amazon Web Services service that hosts the resource that you want to tag" -- so the value is the hosting service's own per-resource code, not an arbitrary one. Recorded behavior: for a batch naming one live VPC ARN and one well-formed but absent VPC ARN, AWS tags the live resource, reports only the absent ARN in FailedResourcesMap, and the code it carries for an absent EC2 VPC is the fixed text 'InvalidID'; the ARN and the vpc id in the entry are values taken from the request. It is a partial failure, never a whole-batch rejection.

Emulator: the batch is partially applied as AWS does, but the FailureInfo for the absent ARN carries ErrorCode 'InvalidVpcID.NotFound' -- the code EC2's own front door uses for an unknown vpc id -- instead of 'InvalidID'. Replay: AssertionError: "the per-resource ErrorCode for an absent vpc was 'InvalidVpcID.NotFound', expected EC2's own InvalidID".

Why: FailureInfo.ErrorCode is the only machine-readable discriminator a client has inside a 200 batch response; callers branch on it to separate a retryable InternalServiceException from a permanent bad-resource failure and to decide whether to re-resolve the ARN. A client that matches the code AWS actually returns for an absent EC2 resource ('InvalidID') sees no match here, so an absent resource is silently classified as unknown/unexpected and the batch is often retried forever or reported as a tooling error.

Fix: the per-resource failure mapping in the resourcegroupstaggingapi TagResources/UntagResources handler -- where the hosting service's refusal is turned into a FailedResourcesMap FailureInfo -- must emit the tagging-path code EC2 returns ('InvalidID') with its StatusCode and message, instead of propagating EC2's front-door InvalidVpcID.NotFound verbatim. No open issue mentions resourcegroupstaggingapi.

Traces: ec2__resourcegroupstaggingapi.tag-and-untag-resources-nonexistent-vpc-rejected-per-resource.

## Evidence
Expected (recorded AWS behavior): rgt.tag_resources(ResourceARNList=[<live vpc arn>, <absent vpc arn>], Tags={k: v}) -> 200; FailedResourcesMap keyed by exactly the absent ARN, its FailureInfo.ErrorCode == 'InvalidID'; the live VPC is tagged.

Actual: FailedResourcesMap is keyed by exactly the absent ARN (correct) but its FailureInfo.ErrorCode == 'InvalidVpcID.NotFound'.
  AssertionError: the per-resource ErrorCode for an absent vpc was 'InvalidVpcID.NotFound', expected EC2's own InvalidID
('InvalidID' is fixed text; the vpc id / ARN in the entry are values from the request.)

## Steps to Reproduce
1. ec2:CreateVpc with CidrBlock 10.93.0.0/16; build its ARN arn:aws:ec2:<region>:<account>:vpc/<vpc-id>.
2. Build a second ARN for a well-formed but nonexistent vpc id (e.g. 'vpc-' + 17 hex chars).
3. Call resourcegroupstaggingapi:TagResources with ResourceARNList=[live arn, absent arn] and one tag.
4. Inspect FailedResourcesMap[absent arn]['ErrorCode']: the emulator returns 'InvalidVpcID.NotFound' where AWS returns 'InvalidID'. Same for UntagResources with TagKeys.
Replay: behavioral check ec2__resourcegroupstaggingapi.tag-and-untag-resources-nonexistent-vpc-rejected-per-resource.
