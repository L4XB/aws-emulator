Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudwatch__cloudwatchomni.deploy-cloudwatch-space-propagated-stack-tags-count-toward-fifty-tag-limit-rejected cloudformation__cloudwatch__cloudwatchomni.deploy-cloudwatch-space-rename-and-retag-in-place-then-stack-delete
Issue-Key: cloudformation__cloudwatch__cloudwatchomni|CreateStack|ValidationError
Issue-Commit: 87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74

# cloudformation__cloudwatch__cloudwatchomni: CreateStack refuses AWS::CloudWatch::Domain and AWS::CloudWatch::Space as unrecognized resource types, so no CloudWatch Omni space scenario can start

> _Note: this issue was identified against the code base at commit `87cf5b48a0ab2cca599521c98e3a88cc5d7a3d74`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause, hit by both failing checks at their very first call.

Cause 1 of 1: CloudFormation's resource-type registry does not carry the CloudWatch Omni types AWS::CloudWatch::Domain and AWS::CloudWatch::Space, so any template declaring them is rejected at template-format validation.
AWS:      Smithy (cloudformation 2010-05-15): CreateStack models the awsQuery common ValidationError (HTTP 400) for a malformed template; `Template format error: Unrecognized resource types: [<types>]` is the refusal AWS reserves for types that genuinely are not in its registry, with the bracketed list taken from the submitted template. AWS does register AWS::CloudWatch::Domain and AWS::CloudWatch::Space, so the recordings show the template ACCEPTED, the stack settling CREATE_COMPLETE with the domain and space provisioned and readable through the cloudwatchomni API, a rename/retag applied in place on update, propagated stack tags counted toward the fifty-tag limit (which is where the tag-limit scenario expects its refusal), and the stack delete removing them.
Emulator: CreateStack answers HTTP 400 ValidationError with `Template format error: Unrecognized resource types: [AWS::CloudWatch::Domain]` for the one-type template and `Template format error: Unrecognized resource types: [AWS::CloudWatch::Domain, AWS::CloudWatch::Space]` for the other. The status (400), the code (ValidationError) and the message template are AWS's for a genuinely unknown type; the defect is that these two types are treated as unknown. No stack is created, so every lifecycle, in-place-update, tag-limit and delete assertion in both scenarios is unreachable.
Why:      CloudWatch Omni domains and spaces cannot be managed as infrastructure-as-code at all — CloudFormation, CDK, SAM and Serverless templates fail at submit time, and because the refusal rejects the WHOLE template, unrelated resources declared alongside them are never created either. A customer also never sees the real refusals these scenarios probe (notably that stack tags propagated onto a space count against its fifty-tag limit), because the stack never exists.
Fix:      the CloudFormation template resource-type registry/dispatch table, plus create/read/update/delete resource handlers for AWS::CloudWatch::Domain and AWS::CloudWatch::Space wired to the cloudwatchomni service's state (including stack-tag propagation and the per-resource tag limit). Open issue 20261122T043035Z-cloudformation-cloudwatchomni-createstack-refuses-every-aws-cloudwatch-omni.md reports the same registry gap for a six-type Omni estate under the cloudformation__cloudwatchomni heading and carries neither of these checks' replay keys.
Traces:   cloudformation__cloudwatch__cloudwatchomni.deploy-cloudwatch-space-propagated-stack-tags-count-toward-fifty-tag-limit-rejected, cloudformation__cloudwatch__cloudwatchomni.deploy-cloudwatch-space-rename-and-retag-in-place-then-stack-delete.

## Evidence
cloudformation__cloudwatch__cloudwatchomni.deploy-cloudwatch-space-propagated-stack-tags-count-toward-fifty-tag-limit-rejected [error]
botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::CloudWatch::Domain]

cloudformation__cloudwatch__cloudwatchomni.deploy-cloudwatch-space-rename-and-retag-in-place-then-stack-delete [error]
botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::CloudWatch::Domain, AWS::CloudWatch::Space]

expected: CreateStack is accepted, the stack settles CREATE_COMPLETE, the domain and space read back through the cloudwatchomni API, the rename/retag update applies in place, the fifty-tag limit refusal is raised by the TAG count (not by template validation), and the stack delete reaches DELETE_COMPLETE.
actual:   HTTP 400 ValidationError at the first CreateStack in both scenarios; no stack, no resources, no verdict on anything the checks exist to grade.

## Steps to Reproduce
1. CreateStack with a template whose only resource is of type AWS::CloudWatch::Domain. Observe 400 ValidationError 'Template format error: Unrecognized resource types: [AWS::CloudWatch::Domain]'.
2. CreateStack with a template declaring both AWS::CloudWatch::Domain and AWS::CloudWatch::Space (the space referencing the domain). Observe the same refusal listing both types.
3. AWS accepts both templates: the stack reaches CREATE_COMPLETE, DescribeStacks/DescribeStackResources list the resources, the cloudwatchomni API reads the domain and space back, an UpdateStack renaming and retagging the space applies in place, stack tags propagated onto the space count toward its fifty-tag limit, and DeleteStack reaches DELETE_COMPLETE.
