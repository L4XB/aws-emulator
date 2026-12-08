Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agent-runtime__lambda__s3vectors.cfn-lambda-missing-trust-policy-negative
Issue-Key: bedrock-agent-runtime__lambda__s3vectors.cfn-lambda-missing-trust-policy-negative|run#10|AssertionError|assert phys_id, f"expected a PhysicalResourceId on the failed resource, got {r!r}"
Issue-Commit: 8f151ebfba61fea86497c38032e5fa0e3466f2f1

# cloudformation DescribeStackResources omits StackResource.PhysicalResourceId for a rolled-back AWS::Lambda::Function resource

> _Note: this issue was identified against the code base at commit `8f151ebfba61fea86497c38032e5fa0e3466f2f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeStackResources

## Description
Cause 1 of 1: DescribeStackResources returns a StackResource with no PhysicalResourceId member for an AWS::Lambda::Function that was rolled back, so a client cannot learn which physical function the stack had (or tried to) create and cannot verify it is gone.

AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation) StackResource.PhysicalResourceId -> PhysicalResourceId (string), documented as "The name or unique identifier that corresponds to a physical instance ID of a resource supported by CloudFormation." CloudFormation assigns a Lambda function's physical id when it issues CreateFunction — the generated name has the shape <stack-name>-<LogicalResourceId>-<generated-suffix> — and keeps reporting that id on the resource after the stack rolls back, while the resource moves through ResourceStatus CREATE_FAILED -> DELETE_IN_PROGRESS -> DELETE_COMPLETE. The id is therefore present on a resource in a non-CREATE_COMPLETE, post-rollback state; it is the only handle a client has for probing the torn-down resource (here: lambda GetFunction on that name, which AWS refuses 404 ResourceNotFoundException with the fixed text "Function not found: " followed by the function ARN built from the request's region, the caller's account id and that physical id). The model marks PhysicalResourceId optional (it is genuinely absent only for a resource CloudFormation never attempted), so the requirement here is: a resource CloudFormation did act on reports its physical id for the whole resource lifecycle, including after deletion during a rollback.

Emulator: the StackResource for LogicalResourceId 'Fn' (ResourceType AWS::Lambda::Function) comes back with StackName, StackId, LogicalResourceId, ResourceType, Timestamp, ResourceStatus=DELETE_COMPLETE and DriftInformation only — PhysicalResourceId is absent entirely (not empty: the member is not serialized). The stack itself did reach a terminal failed state as expected and the resource is correctly not CREATE_COMPLETE, so this is specifically the physical-id member going missing on a rolled-back resource. ResourceStatusReason is also absent, though that member is not asserted by the check.

Why: a client that walks DescribeStackResources to audit or clean up after a failed deployment has no identifier for the resource. Any follow-up call keyed on the physical id — lambda GetFunction/DeleteFunction, tagging, log-group lookup, drift queries — cannot be made at all; the code either KeyErrors on the missing member or silently skips the resource and reports a successful teardown it never checked. It also makes a rolled-back resource indistinguishable from one CloudFormation never attempted.

Fix: the CloudFormation DescribeStackResources handler and the stack-resource state it reads: the per-resource record must retain the physical id assigned at provision time and the serializer must emit PhysicalResourceId for every resource that has one, independent of ResourceStatus (DELETE_COMPLETE included). The same record backs DescribeStackResource/DescribeStackResources/ListStackResources and stack events, so retain it in state rather than filtering it out at serialization. Note the open issue 20261117T184012Z-cloudformation-stepfunctions-3-net-new-causes-on-cloudformation-step-functions.md reports PhysicalResourceId missing from stack EVENTS for Step Functions resources; it does not cover DescribeStackResources or this resource type, so it does not carry this finding.

Traces: bedrock-agent-runtime__lambda__s3vectors.cfn-lambda-missing-trust-policy-negative.

## Evidence
Check bedrock-agent-runtime__lambda__s3vectors.cfn-lambda-missing-trust-policy-negative, [mismatch].

Expected (AWS): DescribeStackResources on the rolled-back stack returns the AWS::Lambda::Function resource with a non-empty PhysicalResourceId (the CloudFormation-generated function name), which the check then feeds to lambda GetFunction and expects 404 ResourceNotFoundException, message "Function not found: arn:aws:lambda:<region>:<account-id>:function:<physical-id>" (fixed text "Function not found: " plus the ARN assembled from the request region, caller account and that physical id).

Actual (emulator): the resource is returned without the member at all, so the assertion at check line 39/1084 fails before GetFunction is ever called:
  AssertionError: expected a PhysicalResourceId on the failed resource, got {'StackName': '<stack-name>', 'StackId': 'arn:aws:cloudformation:<region>:<account>:stack/<stack-name>/<uuid>', 'LogicalResourceId': 'Fn', 'ResourceType': 'AWS::Lambda::Function', 'Timestamp': <ts>, 'ResourceStatus': 'DELETE_COMPLETE', 'DriftInformation': {'StackResourceDriftStatus': 'NOT_CHECKED'}}
(the stack name, stack id, uuid and timestamp above are this run's values, not requirements; the requirement is that PhysicalResourceId is present.)

Preceding assertions that PASSED, establishing the state: the stack reached a terminal failed status in {CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED}, and a AWS::Lambda::Function resource is present in DescribeStackResources with ResourceStatus != CREATE_COMPLETE.

## Steps to Reproduce
1. CreateStack with a template containing an AWS::IAM::Role whose AssumeRolePolicyDocument grants sts:AssumeRole to Principal {"Service": "ec2.amazonaws.com"} (i.e. a principal Lambda cannot assume), plus an AWS::Lambda::Function (Runtime python3.12, Handler index.handler, inline Code.ZipFile, Role = Fn::GetAtt [ExecRole, Arn]) and an Output Ref'ing the function. Capabilities CAPABILITY_IAM, CAPABILITY_NAMED_IAM.
2. Poll DescribeStacks until StackStatus is terminal; it settles in a failed/rolled-back state.
3. Call DescribeStackResources(StackName=<that stack>) and take the entry whose ResourceType is AWS::Lambda::Function (LogicalResourceId 'Fn').
4. Observe ResourceStatus=DELETE_COMPLETE and NO PhysicalResourceId key in the returned StackResource. AWS returns the CloudFormation-generated function name there.
5. Consequence: lambda GetFunction(FunctionName=<physical id>) cannot be issued, so the documented 404 ResourceNotFoundException "Function not found: arn:aws:lambda:<region>:<account>:function:<physical-id>" cannot be observed.
