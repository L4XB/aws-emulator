Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__cloudformation.deploy-application-inference-profile-reads-back-and-is-gone-after-delete
Issue-Key: bedrock__cloudformation.deploy-application-inference-profile-reads-back-and-is-gone-after-delete|run#32|AssertionError|assert status == "UPDATE_COMPLETE", f"tag update ended {status!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: bbf06ad09bac5592cea8c18c528269b98a317977

# bedrock__cloudformation: a tag-only UpdateStack over AWS::Bedrock::ApplicationInferenceProfile rolls back — the stack ends UPDATE_ROLLBACK_COMPLETE instead of UPDATE_COMPLETE

> _Note: this issue was identified against the code base at commit `bbf06ad09bac5592cea8c18c528269b98a317977`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
One net-new root cause in the CloudFormation stack-update path for Bedrock application inference profiles.

Cause 1 of 1: an UpdateStack whose only template change is the value of a `Tags` entry on an `AWS::Bedrock::ApplicationInferenceProfile` resource is not applied in place — the update fails and the stack rolls back.

AWS: recorded behavior only (CloudFormation resource-provider behavior is not in the Smithy API model; the Smithy `UpdateStack` operation itself only accepts the template and returns the StackId, and `DescribeStacks` reports the resulting `StackStatus`). The recording shows: a stack holding one `AWS::Bedrock::ApplicationInferenceProfile` reaches `CREATE_COMPLETE`; a second UpdateStack with the same template except for the `Tags` entry value is a NON-replacing, in-place update — CloudFormation applies it by tagging the existing profile (Bedrock `TagResource`/`UntagResource`), the stack reaches `StackStatus` = `UPDATE_COMPLETE`, the stack's `ProfileArn` output still names the SAME profile ARN, and `ListTagsForResource` on that ARN then reports the new tag value alongside the propagated stack tag and CloudFormation's own `aws:cloudformation:stack-name` / `aws:cloudformation:logical-id` / `aws:cloudformation:stack-id` tags. No resource is replaced and nothing is deleted.

Emulator: the update goes terminal in `UPDATE_ROLLBACK_COMPLETE` — the resource's update is treated as a failure and the whole stack is rolled back to its pre-update state. The tag value is therefore never applied, and the check stops at the stack status before it can read the post-update tags.

Why: a client cannot update a deployed Bedrock inference-profile stack at all. Every `cdk deploy` / `aws cloudformation update-stack` / change-set execution over such a stack reports a rolled-back update, so routine re-tagging (cost-centre, ownership) and any other in-place property change appear to fail; CI pipelines that gate on `UPDATE_COMPLETE` break, and automation that treats `UPDATE_ROLLBACK_COMPLETE` as a deployment failure aborts even though the template is valid and AWS would have accepted it.

Fix: the CloudFormation crate's stack-update executor together with the `AWS::Bedrock::ApplicationInferenceProfile` resource provider — the provider needs an update handler that diffs the declared properties, applies a `Tags`-only (and any other non-create-only) change in place against the existing profile via the Bedrock control plane's tag operations, keeps the same physical resource id, and reports resource `UPDATE_COMPLETE` so the stack settles in `UPDATE_COMPLETE` instead of failing the resource and rolling the stack back. Related but NOT covering (different resource types, same shape of defect): open issues 20261209T124555Z-acm-cloudformation-aws-certificatemanager-acmeexternalaccountbinding-unregistered-and-every.md (every in-place/tag-only certificate update rolls back) and 20261209T124555Z-cloudformation-route53-route-53-cloudformation-replacement-in-place-updates-of.md (in-place Route 53 updates roll back as NotImplemented); neither carries this check's replay key.

Traces: behavioral check `bedrock__cloudformation.deploy-application-inference-profile-reads-back-and-is-gone-after-delete` — the create, Ref/GetAtt and first tag read-back all pass; the check fails at the tag-only UpdateStack, so the remaining assertions of that check (the post-update tag set, and after DeleteStack the 404 `ResourceNotFoundException` "Inference profile not found." from GetInferenceProfile plus "Inference Profile not found." from TagResource) are unreached and unverified.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout.

[mismatch] bedrock__cloudformation.deploy-application-inference-profile-reads-back-and-is-gone-after-delete
  check_bedrock__cloudformation_deploy_application_inference_profile_reads_back_and_is_gone_after_delete.py, line 296, in run
    assert status == "UPDATE_COMPLETE", f"tag update ended {status!r}"
  AssertionError: tag update ended 'UPDATE_ROLLBACK_COMPLETE'

Sequence exercised (stack and profile names are per-run unique values, not requirements):
1. CreateStack with one resource `Profile` of type `AWS::Bedrock::ApplicationInferenceProfile`, Properties = {InferenceProfileName, Description, ModelSource.CopyFrom = <a SYSTEM_DEFINED profile ARN for amazon.nova-micro-v1:0>, Tags = [{Key: "sim2real-cost-centre", Value: "alpha"}]}, plus stack-level Tags [{Key: "sim2real", Value: <stack name>}]. -> reaches CREATE_COMPLETE; Ref/GetAtt InferenceProfileArn/InferenceProfileId/Type, GetInferenceProfile fields and the tag set {sim2real, aws:cloudformation:stack-name, aws:cloudformation:logical-id, aws:cloudformation:stack-id, sim2real-cost-centre=alpha} all verify.
2. UpdateStack with the identical template except Tags value "alpha" -> "bravo", then poll DescribeStacks(StackName=<StackId>) for a terminal StackStatus.

Expected (AWS): StackStatus = "UPDATE_COMPLETE"; the stack's ProfileArn output unchanged; ListTagsForResource on that ARN reports sim2real-cost-centre = "bravo" with the four propagated/system tags unchanged.
Actual (emulator): StackStatus = "UPDATE_ROLLBACK_COMPLETE" — the in-place tag update failed and the stack was rolled back, so the new tag value is never applied.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. ListInferenceProfiles(typeEquals="SYSTEM_DEFINED") and pick a profile whose id ends in "amazon.nova-micro-v1:0"; note its ARN.
3. CreateStack with a template declaring one `AWS::Bedrock::ApplicationInferenceProfile` named `Profile` with InferenceProfileName, Description, ModelSource.CopyFrom = that ARN and Tags = [{Key: "sim2real-cost-centre", Value: "alpha"}]; wait for CREATE_COMPLETE.
4. UpdateStack(StackName=<StackId>) with the same template except the tag Value = "bravo"; poll DescribeStacks(StackName=<StackId>) until StackStatus is terminal.
5. Observe StackStatus = "UPDATE_ROLLBACK_COMPLETE"; AWS reports "UPDATE_COMPLETE". DescribeStackEvents shows the Profile resource failing its update rather than updating in place.
6. After the fix, the same stack must report UPDATE_COMPLETE, keep the same ProfileArn output, and ListTagsForResource on that ARN must report sim2real-cost-centre = "bravo" together with the propagated sim2real and aws:cloudformation:* tags. Re-replay behavioral check bedrock__cloudformation.deploy-application-inference-profile-reads-back-and-is-gone-after-delete to confirm it runs through to the post-delete not-found assertions.
