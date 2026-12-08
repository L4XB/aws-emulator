Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.create-stack-with-snippet-macro-without-auto-expand-rejected
Issue-Key: cloudformation|DescribeStackResource|ValidationError
Issue-Commit: 8e5c6f7b43acb60e5aec6430a3a65b4d5056a6e6

# cloudformation__lambda: a resource-position Fn::Transform macro snippet expands to nothing — the stack reaches CREATE_COMPLETE but the expanded logical id is not a resource of the stack

> _Note: this issue was identified against the code base at commit `8e5c6f7b43acb60e5aec6430a3a65b4d5056a6e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One root cause, grounded in one failing check.

Cause 1 of 1: a template resource whose body is an `Fn::Transform` snippet naming a Lambda-backed `AWS::CloudFormation::Macro` is never replaced by the fragment the macro returns, so the stack completes with that logical id absent.

AWS: recorded behavior only — CloudFormation templates are not described by the Smithy model, so the requirement here comes from the recording and from AWS's documented macro semantics (https://docs.aws.amazon.com/AWSCloudFormation/latest/UserGuide/template-macros-overview.html). A resource written as `"<LogicalId>": {"Fn::Transform": {"Name": "<macro>", "Parameters": {...}}}` is processed before provisioning: the macro function is invoked with that snippet and its `fragment` becomes the resource body under the SAME logical id. CreateStack on such a template is refused `InsufficientCapabilitiesException` / `Requires capabilities : [CAPABILITY_AUTO_EXPAND]` until the capability is acknowledged, and no stack is created by the refused call; once `CAPABILITY_AUTO_EXPAND` is passed the stack reaches `CREATE_COMPLETE` and `DescribeStackResource(StackName=<stack>, LogicalResourceId=<LogicalId>)` answers a `StackResourceDetail` whose `ResourceType` is the type the macro returned (here `AWS::CloudFormation::WaitConditionHandle`).

Emulator: the capability gate and the post-refusal behavior are correct (the un-acknowledged CreateStack is refused with that exact code and message, and DescribeStacks then reports the stack does not exist — those assertions passed). With `CAPABILITY_AUTO_EXPAND` the stack also reaches `CREATE_COMPLETE`. But `DescribeStackResource` for the snippet's logical id is then refused HTTP 400 `ValidationError` with message `Resource <LogicalId> does not exist for stack <stack-arn>` — the macro's returned fragment was never spliced into the template's `Resources`, so the stack completed having created nothing for that logical id. (In the recorded failure the logical id is `Expanded` and the stack arn is per-run; neither value is part of the requirement — the message wording itself is AWS's correct wording for a genuinely missing resource, so the defect is the missing resource, not the message.)

Why: a client deploying a macro-driven template is told the stack succeeded while none of the resources the macro was supposed to produce exist. Every later `Ref`, `Fn::GetAtt`, `DescribeStackResource` or `DescribeStackResources` against the expanded logical id fails with a not-found ValidationError, drift and delete see nothing to act on, and there is no signal at deploy time that the expansion was dropped — the stack status is indistinguishable from a real success.

Fix: the CloudFormation template-transform stage — resource-position `Fn::Transform` handling in the macro expansion that runs before resource provisioning. It must invoke the named macro with the snippet, and splice the returned `fragment` in as the resource body under the snippet's own logical id (the same path already gates on CAPABILITY_AUTO_EXPAND, so the gate is reached and only the substitution is missing).

Traces: cloudformation__lambda.create-stack-with-snippet-macro-without-auto-expand-rejected.

Open issues 20261127T225047Z-cloudformation-lambda-9-net-new-causes-resource-schema.md and 20261201T231516Z-cloudformation-lambda-2-causes-the-sam-transform-never.md cover other transform/resource-schema causes under this heading; neither carries this check's replay key.

## Evidence
Expected (AWS): after `CreateStack(..., Capabilities=["CAPABILITY_AUTO_EXPAND"])` on a template whose only resource is `{"Expanded": {"Fn::Transform": {"Name": <macro>, "Parameters": {"ResourceType": "AWS::CloudFormation::WaitConditionHandle"}}}}`, the stack is CREATE_COMPLETE and `DescribeStackResource(LogicalResourceId="Expanded")` returns `StackResourceDetail.ResourceType == "AWS::CloudFormation::WaitConditionHandle"`.

Actual (emulator): the stack is CREATE_COMPLETE, then `DescribeStackResource` is refused —
`botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the DescribeStackResource operation: Resource Expanded does not exist for stack arn:aws:cloudformation:us-west-2:000000000000:stack/sim2real-xsvc-aeuse-<id>/<uuid>`
(the stack name/arn and uuid are per-run values).

The earlier graded steps in the same check passed, which localises the defect: the un-acknowledged CreateStack was correctly refused `('InsufficientCapabilitiesException', 'Requires capabilities : [CAPABILITY_AUTO_EXPAND]')`, and DescribeStacks for that name correctly answered `('ValidationError', 'Stack with id <name> does not exist')`.

## Steps to Reproduce
1. Deploy a stack containing a python3.13 `AWS::Lambda::Function` whose handler returns `{'requestId': event['requestId'], 'status': 'success', 'fragment': {'Type': event['params']['ResourceType']}}`, plus an `AWS::CloudFormation::Macro` naming that function.
2. CreateStack a second template whose only resource is `{"Expanded": {"Fn::Transform": {"Name": <macro name>, "Parameters": {"ResourceType": "AWS::CloudFormation::WaitConditionHandle"}}}}` with no Capabilities — confirm the InsufficientCapabilitiesException refusal (this already works).
3. CreateStack the same template with `Capabilities=["CAPABILITY_AUTO_EXPAND"]` and wait for the terminal status: it reports CREATE_COMPLETE.
4. Call `DescribeStackResource(StackName=<stack id>, LogicalResourceId="Expanded")` — it is refused ValidationError 'Resource Expanded does not exist for stack <arn>' instead of returning a StackResourceDetail of type AWS::CloudFormation::WaitConditionHandle.
5. Re-replay cloudformation__lambda.create-stack-with-snippet-macro-without-auto-expand-rejected.
