Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ssm__ssm-quicksetup.deploy-ssmquicksetup-lifecycle-automation-resource-key-change-replaces-association cloudformation__ssm__ssm-quicksetup.deploy-ssmquicksetup-lifecycle-automation-runbook-without-execution-mode-rejected cloudformation__ssm__ssm-quicksetup.deploy-ssmquicksetup-lifecycle-automation-runs-document-on-create-and-update-then-delete
Issue-Key: cloudformation__ssm__ssm-quicksetup|CreateStack|ValidationError
Issue-Commit: 1d27b396dfbec6c00488fd294aeff77f0ac8dba7

# cloudformation__ssm__ssm-quicksetup: AWS::SSMQuickSetup::LifecycleAutomation is not a registered resource type, so CreateStack refuses every lifecycle-automation template and all three deploy checks never create a stack

> _Note: this issue was identified against the code base at commit `1d27b396dfbec6c00488fd294aeff77f0ac8dba7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the CloudFormation resource-type registry does not contain AWS::SSMQuickSetup::LifecycleAutomation, so template validation rejects the whole template at CreateStack and no stack is ever created. All three failing checks under the `cloudformation__ssm__ssm-quicksetup` heading die on their very first CreateStack call with the identical refusal, so this is one root cause.

AWS: AWS::SSMQuickSetup::LifecycleAutomation is a published CloudFormation resource type (SSM Quick Setup; model com-amazonaws-ssmquicksetup-quicksetup is present in the checkout). CreateStack accepts a template declaring it, the stack proceeds through CREATE_COMPLETE, and the resource is realised as an SSM association of the referenced Automation document: Ref and Fn::GetAtt AssociationId and the resource's PhysicalResourceId are all the association id; the association carries the template's AutomationParameters plus an ExecutionMode of Create/Update/Delete per lifecycle event, and the template's Tags. Recorded behavior only for the per-lifecycle association semantics (the Smithy model for ssm-quicksetup covers the Quick Setup API, not the CFN resource provider); the checks then exercise (a) the create/update/delete round trip, (b) replacement of the association when ResourceKey changes, and (c) the refusal of a runbook that declares no ExecutionMode parameter. None of those is reached today.

Emulator: CreateStack answers HTTP 400 with error code `ValidationError` and message `Template format error: Unrecognized resource types: [AWS::SSMQuickSetup::LifecycleAutomation]`. Fixed text of that message is `Template format error: Unrecognized resource types: [` ... `]`; the bracketed list is taken from the submitted template's resource types — it is not a per-run value. The stack is never created, so nothing downstream (stack events, Outputs, the SSM association, the runbook execution) is exercised.

Why: any template, CDK app or Quick Setup estate that declares a lifecycle automation cannot be deployed at all, and the emulator misreports a supported resource type as a template *format* error — a client cannot distinguish an unsupported emulator type from a genuinely malformed template, and sees a deploy-time hard failure where AWS succeeds.

Fix: register AWS::SSMQuickSetup::LifecycleAutomation in the CloudFormation resource-type registry and add its create/update/delete handlers to the SSM Quick Setup resource-provider layer, backed by SSM association state (Ref/PhysicalResourceId = association id, GetAtt AssociationId, AutomationParameters + injected ExecutionMode, resource Tags propagated to the association).

Related but not covering: open issue 20261201T200958Z-cloudformation-ssm-3-causes-a-deleted-stack-leaves.md describes the same registry gap as its Cause 3, but it is keyed on the `cloudformation__ssm` checks (deploy-ssmquicksetup-lifecycleautomation-missing-automation-document-rejected, ...-round-trip-then-update-and-delete) and carries none of the three replay keys below; the replay report marks none of these three checks as already filed or owned. A fixer closing that issue should re-replay these three checks too.

Traces: cloudformation__ssm__ssm-quicksetup.deploy-ssmquicksetup-lifecycle-automation-resource-key-change-replaces-association, cloudformation__ssm__ssm-quicksetup.deploy-ssmquicksetup-lifecycle-automation-runbook-without-execution-mode-rejected, cloudformation__ssm__ssm-quicksetup.deploy-ssmquicksetup-lifecycle-automation-runs-document-on-create-and-update-then-delete.

## Evidence
All three checks [error] at the first CreateStack:

Expected: CreateStack accepts a template whose Resources include {"Lifecycle": {"Type": "AWS::SSMQuickSetup::LifecycleAutomation", "Properties": {"AutomationDocument": {"Ref": "Runbook"}, "ResourceKey": <key>, "AutomationParameters": {...}, "Tags": {...}}}} alongside AWS::SSM::Document and AWS::IAM::Role, and the stack reaches CREATE_COMPLETE with Ref/GetAtt AssociationId/PhysicalResourceId all equal to the created SSM association id.

Actual (identical for all three):
  botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::SSMQuickSetup::LifecycleAutomation]

Message anatomy: fixed text `Template format error: Unrecognized resource types: [...]`; the bracketed type list is a value taken from the request's template. Status 400, error code ValidationError.

Because the create is refused, every later assertion in these checks (association parameters incl. ExecutionMode Create/Update/Delete, association tags, the runbook's parameter write, the AssociationVersion step on update, the replacement on ResourceKey change, and the ExecutionMode-missing rejection) is unreached and unverified.

## Steps to Reproduce
1. Call CreateStack with any template that declares a resource of type AWS::SSMQuickSetup::LifecycleAutomation — e.g. Resources: {Runbook: AWS::SSM::Document (DocumentType Automation, with an ExecutionMode parameter), RunbookRole: AWS::IAM::Role, Lifecycle: {Type: AWS::SSMQuickSetup::LifecycleAutomation, Properties: {AutomationDocument: {Ref: Runbook}, ResourceKey: <name>, AutomationParameters: {AutomationAssumeRole: [...], ParameterName: [...], Marker: [...]}, Tags: {...}}}}, Capabilities=[CAPABILITY_IAM].
2. Observe the call itself is refused: HTTP 400 ValidationError, `Template format error: Unrecognized resource types: [AWS::SSMQuickSetup::LifecycleAutomation]`. No stack id is returned and DescribeStacks on the name reports it does not exist.
3. Expected: CreateStack returns a StackId, the stack settles CREATE_COMPLETE, and ssm:ListAssociations for the runbook shows one association whose id equals Ref of the Lifecycle resource.
