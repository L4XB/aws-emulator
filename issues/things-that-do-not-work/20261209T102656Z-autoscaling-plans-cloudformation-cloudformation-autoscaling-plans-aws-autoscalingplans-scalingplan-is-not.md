Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: autoscaling-plans__cloudformation.deploy-scaling-plan-round-trip-update-and-stack-delete autoscaling-plans__cloudformation.deploy-scaling-plan-max-below-min-capacity-rejected
Issue-Key: autoscaling-plans__cloudformation|CreateStack|ValidationError
Issue-Commit: ae4cf013b972e56d09d6ce5d20f2d54091f00478

# cloudformation__autoscaling-plans: AWS::AutoScalingPlans::ScalingPlan is not a registered resource type — CreateStack refuses every scaling-plan template with "Unrecognized resource types"

> _Note: this issue was identified against the code base at commit `ae4cf013b972e56d09d6ce5d20f2d54091f00478`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: CloudFormation's template resource-type registry does not contain AWS::AutoScalingPlans::ScalingPlan, so CreateStack refuses any template that declares one before any resource is provisioned. This single cause blocks both CloudFormation+Auto Scaling Plans deploy checks (deploy-scaling-plan-round-trip-update-and-stack-delete, deploy-scaling-plan-max-below-min-capacity-rejected): neither check can reach the behavior it grades, because the stack is never created.

AWS: AWS::AutoScalingPlans::ScalingPlan is a published CloudFormation resource type (properties ApplicationSource and ScalingInstructions; Ref returns the plan ARN; Fn::GetAtt supports ScalingPlanName, ScalingPlanArn and ScalingPlanVersion). On real AWS, CreateStack with a template whose only non-DynamoDB resource is of this type is ACCEPTED: it answers 200 with a StackId, and the stack then settles CREATE_COMPLETE (valid bounds) or ROLLBACK_COMPLETE with a BoundPlan CREATE_FAILED row whose reason is the resource-handler envelope 'Resource handler returned message: "<AutoScalingPlans error message> (Service: AutoScalingPlans, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' when the instruction's MaxCapacity is below its MinCapacity. Smithy (cloudformation CreateStack): the modeled client errors are AlreadyExistsException, InsufficientCapabilitiesException, LimitExceededException and TokenAlreadyExistsException — the 'Template format error: Unrecognized resource types: [...]' ValidationError is CloudFormation's common template-validation refusal, reserved for a type the service genuinely does not know. Recorded behavior shows the accepted path for this type.

Emulator: CreateStack is refused synchronously with HTTP 400, error code 'ValidationError', message 'Template format error: Unrecognized resource types: [AWS::AutoScalingPlans::ScalingPlan]'. In that message the fixed text is 'Template format error: Unrecognized resource types: [' ... ']'; the variable part is the list of type names taken from the request's template — so the emulator is correctly formatting a refusal it should never be issuing for this type. No stack id is returned and no stack is created, so DescribeStacks/DescribeStackEvents/DescribeStackResource have nothing to report and no scaling plan is ever sourced from a stack.

Why: a client that provisions Auto Scaling Plans declaratively (the normal path — CloudFormation is the only way to use ApplicationSource.CloudFormationStackARN) cannot deploy at all. The failure is also mis-classified: a template-format ValidationError tells the client its template is malformed, so CI and IaC tooling (CDK, SAM, Serverless) fail at submit time with a message blaming the author rather than the service, and the whole downstream contract (Ref/GetAtt values for the plan, the stack-sourced plan appearing in DescribeScalingPlans, the plan driving Application Auto Scaling scalable targets and policies, and teardown of plan + scalable target on DeleteStack) is unreachable and untested.

Fix: CloudFormation's template resource-type registry / provisioning dispatch — register AWS::AutoScalingPlans::ScalingPlan with its property schema (ApplicationSource, ScalingInstructions) and its Ref / GetAtt (ScalingPlanName, ScalingPlanArn, ScalingPlanVersion) resolution, and wire its create/update/delete handler to the autoscaling-plans CreateScalingPlan / UpdateScalingPlan / DeleteScalingPlan operations so a refusal from that service surfaces as the resource's CREATE_FAILED reason with HandlerErrorCode InvalidRequest rather than as a synchronous template-format error.

Traces: both failing checks below error out on the very first CreateStack call, with the identical ClientError.

## Evidence
Expected (AWS): CreateStack with a template declaring {"Type": "AWS::AutoScalingPlans::ScalingPlan", "Properties": {"ApplicationSource": {"CloudFormationStackARN": {"Ref": "AWS::StackId"}}, "ScalingInstructions": [...]}} returns HTTP 200 with a StackId; the stack then settles CREATE_COMPLETE, and the plan reads back through DescribeScalingPlans with ApplicationSources=[{CloudFormationStackARN: <stack id>}]. For MaxCapacity < MinCapacity the stack settles ROLLBACK_COMPLETE with a single BoundPlan CREATE_FAILED event whose reason is 'Resource handler returned message: "Maximum capacity cannot be less than minimum capacity (Service: AutoScalingPlans, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest)' and no DescribeEvents VALIDATION_ERROR OperationEvent.

Actual (emulator): botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::AutoScalingPlans::ScalingPlan]
HTTP 400, Error.Code = ValidationError. Identical for both checks; no stack is created, so every subsequent assertion in each check is unreachable.

## Steps to Reproduce
1. Build and boot the emulator.
2. aws cloudformation create-stack --stack-name asp-probe --template-body '{"AWSTemplateFormatVersion":"2010-09-09","Resources":{"BoundTable":{"Type":"AWS::DynamoDB::Table","Properties":{"TableName":"asp-probe-tbl","BillingMode":"PROVISIONED","AttributeDefinitions":[{"AttributeName":"k","AttributeType":"S"}],"KeySchema":[{"AttributeName":"k","KeyType":"HASH"}],"ProvisionedThroughput":{"ReadCapacityUnits":3,"WriteCapacityUnits":1}}},"BoundPlan":{"Type":"AWS::AutoScalingPlans::ScalingPlan","Properties":{"ApplicationSource":{"CloudFormationStackARN":{"Ref":"AWS::StackId"}},"ScalingInstructions":[{"ServiceNamespace":"dynamodb","ResourceId":{"Fn::Sub":"table/${BoundTable}"},"ScalableDimension":"dynamodb:table:ReadCapacityUnits","MinCapacity":3,"MaxCapacity":6,"TargetTrackingConfigurations":[{"PredefinedScalingMetricSpecification":{"PredefinedScalingMetricType":"DynamoDBReadCapacityUtilization"},"TargetValue":70.0}]}]}}}}'
3. Observe HTTP 400 ValidationError 'Template format error: Unrecognized resource types: [AWS::AutoScalingPlans::ScalingPlan]' instead of a 200 with a StackId.
4. Repeat with MaxCapacity 2 and MinCapacity 3 to see the rejection path is equally unreachable.
