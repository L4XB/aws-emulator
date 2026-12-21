Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling-plans__cloudformation.deploy-scaling-plan-round-trip-update-and-stack-delete
Issue-Key: autoscaling-plans__cloudformation.deploy-scaling-plan-round-trip-update-and-stack-delete|run#23|AssertionError|assert source == {"CloudFormationStackARN": stack_id, "TagFilters": []}, (
Issue-Finder-Service: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService
Issue-Trace-Services: com.amazonaws.autoscalingplans#AnyScaleScalingPlannerFrontendService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: f64af79e3b69eb2334fd8d09bc710ff2efaf72a8

# DescribeScalingPlans omits ApplicationSource.TagFilters instead of answering an unset tag set as an empty list

> _Note: this issue was identified against the code base at commit `f64af79e3b69eb2334fd8d09bc710ff2efaf72a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeScalingPlans

## Description
This issue carries 1 cause, grounded in the behavioral check listed under the suite heading `autoscaling-plans__cloudformation`. The defect itself is in the Auto Scaling Plans service's DescribeScalingPlans response serialization; CloudFormation is only the deployer that produced the plan (a stack-sourced plan is the shape that exposes it, because that is the ApplicationSource variant that carries no tag filters).

Cause 1 of 1: an ApplicationSource that was supplied as a CloudFormation stack ARN alone reads back with its TagFilters member missing entirely, instead of present-and-empty.
AWS: Smithy (com.amazonaws.autoscalingplans) models ApplicationSource as a structure with exactly two optional members, CloudFormationStackARN (target XmlString, doc "The Amazon Resource Name (ARN) of a AWS CloudFormation stack.") and TagFilters (target TagFilters, a list, doc "A set of tags (up to 50)."); ScalingPlan.ApplicationSource is @required. Recorded behavior: a plan whose source is a stack ARN is described with BOTH members — the stack ARN and `TagFilters: []` — i.e. the service answers an application source with no tag filters as an empty list rather than by omitting the member. The complementary variant is symmetric: a tag-filter source reads back with its TagFilters populated. The call succeeds in both AWS and the emulator (HTTP 200), so there is no status or error code divergence here; the divergence is purely the serialized shape of the ApplicationSource structure.
Emulator: DescribeScalingPlans returns `ApplicationSource = {'CloudFormationStackARN': '<this stack's StackId>'}` — the TagFilters key is absent from the structure. (The stack id in the recorded failure is a per-run generated value and is not itself a requirement; what is required is the presence of the TagFilters member.)
Why: a client that reads `plan["ApplicationSource"]["TagFilters"]` — to decide whether a plan is stack-sourced or tag-sourced, to list the tags a plan matches on, or to compare an application source it submitted against the one the service echoes back — gets a KeyError/absent-field against the emulator where AWS always hands it a list. Round-trip equality against the source a caller passed in (or against a previously described plan) therefore never holds, and tooling that diffs desired-vs-actual application sources reports a spurious drift on every stack-sourced plan.
Fix: the DescribeScalingPlans response serializer (and any shared ApplicationSource serialization used by the describe paths) in the autoscaling-plans crate must emit TagFilters unconditionally, defaulting to an empty list when the stored plan record has no tag filters; alternatively the plan record in the service's state should normalise an absent tag-filter set to an empty collection at create/update time so the serializer has a list to emit.
Traces: autoscaling-plans__cloudformation.deploy-scaling-plan-round-trip-update-and-stack-delete (assertion at check line 307).

Note on scope: the open issue 20261022T175157Z-auto-scaling-plans-plan-lifecycle-has-no-application.md covers the plan lifecycle (Application Auto Scaling side effects, StatusMessage, deferred resource validation, the update interlock) and 20261022T112048Z-autoscaling-plans-describe-envelopes-drop-status-and-policy.md covers missing StatusMessage/ScalingPolicies in the describe envelopes. Neither names ApplicationSource.TagFilters, so this is net-new.

## Evidence
Suite: simparity-behavioral-aws-v1. autoscaling-plans__cloudformation 1/2 passed (1 failed).

Check autoscaling-plans__cloudformation.deploy-scaling-plan-round-trip-update-and-stack-delete, at check line 307:
  assert source == {"CloudFormationStackARN": stack_id, "TagFilters": []}
  AssertionError: ApplicationSource {'CloudFormationStackARN': 'arn:aws:cloudformation:us-west-2:000000000000:stack/sim2real-cfnasp-rt-385cd0ef1889/616ff785-3f6a-164c-dfe7-21af718b8fcb'}, expected only this stack's id

Expected (AWS): the described plan's ApplicationSource is {"CloudFormationStackARN": <the stack's StackId>, "TagFilters": []} — the stack ARN the template's ApplicationSource named via {"Ref": "AWS::StackId"}, plus an empty TagFilters list.
Actual (emulator): {"CloudFormationStackARN": <the stack's StackId>} — TagFilters absent.

Everything the check asserts before line 307 passed against the emulator: the stack reached CREATE_COMPLETE, Ref / GetAtt ScalingPlanArn / GetAtt ScalingPlanVersion matched the expected plan ARN and "1", DescribeStackResource's PhysicalResourceId matched the Ref, DescribeScalingPlans(ApplicationSources=[{CloudFormationStackARN: <stack id>}]) returned exactly the one plan at version 1, and it settled StatusCode 'Active'. The sole divergence is the missing TagFilters member of the returned ApplicationSource structure.

Model evidence (Smithy, com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice): shape ApplicationSource = structure { CloudFormationStackARN: XmlString, TagFilters: TagFilters (list) }; shape ScalingPlan declares ApplicationSource as @required.

(The stack id, plan name and table name in the message are per-run generated values; they are not part of the requirement.)

## Steps to Reproduce
1. Point the behavioral harness at the emulator (crate services/service-com-amazonaws-autoscalingplans-anyscalescalingplannerfrontendservice, plus cloudformation, dynamodb and application-autoscaling).
2. CreateStack with a template containing an AWS::DynamoDB::Table (BILLING MODE PROVISIONED, RCU 2 / WCU 1) and an AWS::AutoScalingPlans::ScalingPlan whose Properties.ApplicationSource is {"CloudFormationStackARN": {"Ref": "AWS::StackId"}} and whose single ScalingInstruction targets dynamodb:table:ReadCapacityUnits on that table (MinCapacity 2, MaxCapacity 6, one predefined DynamoDBReadCapacityUtilization target-tracking configuration at TargetValue 60.0). Wait for CREATE_COMPLETE.
3. Call autoscaling-plans DescribeScalingPlans(ApplicationSources=[{"CloudFormationStackARN": "<the stack's StackId>"}]) and read the single returned plan's ApplicationSource.
4. Observe it is {"CloudFormationStackARN": "<StackId>"} with no TagFilters key, instead of {"CloudFormationStackARN": "<StackId>", "TagFilters": []}. Equivalently, reading plan["ApplicationSource"]["TagFilters"] raises KeyError against the emulator where AWS returns [].
5. The same omission is visible via DescribeScalingPlans(ScalingPlanNames=["<plan name from GetAtt ScalingPlanName>"]) — no CloudFormation stack is required to observe it once a plan has been created with an ApplicationSource that carries only a CloudFormationStackARN.
