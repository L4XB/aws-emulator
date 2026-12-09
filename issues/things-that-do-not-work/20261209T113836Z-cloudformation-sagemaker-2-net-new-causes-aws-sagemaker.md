Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sagemaker.deploy-sagemaker-cfn-app-for-absent-user-profile-rejected cloudformation__sagemaker.deploy-cfn-sagemaker-model-package-group-description-over-maximum-rejected
Issue-Key: cloudformation__sagemaker|UpdateStack|ValidationError
Issue-Key: cloudformation__sagemaker.deploy-cfn-sagemaker-model-package-group-description-over-maximum-rejected|run#23|AssertionError|assert got == want, f"the over-long description ended {got!r}, expected {want!r}"
Issue-Commit: f5b69fe9023f6f573bbf24a5ef82c398151c80c1

# cloudformation__sagemaker: 2 net-new causes — AWS::SageMaker::App is not in the template resource-type registry, and a maxLength property violation is provisioned-then-rolled-back instead of emitting a PROPERTY_VALIDATION VALIDATION_ERROR event

> _Note: this issue was identified against the code base at commit `f5b69fe9023f6f573bbf24a5ef82c398151c80c1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateStack

## Description
Two independent net-new root causes under this service heading. This issue bundles TWO causes and BOTH must be closed before submitting.

Cause 1 of 2: the CloudFormation template resource-type registry does not know AWS::SageMaker::App, so a stack operation whose template declares that type is refused at template validation.
Failing check ids: cloudformation__sagemaker.deploy-sagemaker-cfn-app-for-absent-user-profile-rejected

AWS:      recorded behavior only — resource-type support is a CloudFormation registry fact, not a Smithy fact. The SageMaker Smithy model (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) models the control-plane operations this type fronts (CreateApp/DescribeApp/DeleteApp). In AWS, UpdateStack for a template whose Resources declare AWS::SageMaker::App returns 200 with a StackId, the stack walks UPDATE_IN_PROGRESS to a terminal status, and when the App names a UserProfileName that does not exist the App resource reaches CREATE_FAILED with a `Resource handler returned message: "..." (RequestToken: <uuid>, HandlerErrorCode: <code>)` reason and the stack rolls back. `Template format error: Unrecognized resource types: [<types>]` is the ValidationError AWS reserves for a type that genuinely is not in the registry; AWS::SageMaker::App is in it.
Emulator: UpdateStack is refused up front with HTTP 400, code `ValidationError`, message `Template format error: Unrecognized resource types: [AWS::SageMaker::App]`. Fixed text: `Template format error: Unrecognized resource types: [` … `]`; the bracketed list is taken from the request's template. Because the refusal happens in template validation, nothing downstream is exercised — the check can never observe the App resource's handler refusal for an absent user profile.
Why:     a client that deploys Studio Apps as CloudFormation (the normal path for Studio/JupyterLab/CodeEditor apps) cannot create or update such a stack at all, and the failure arrives as a client-side template error, so the client concludes its own template is malformed rather than that the emulator lacks the type. No retry or parameter change can succeed.
Fix:      the CloudFormation template/resource-type registry and its per-type provisioners — register AWS::SageMaker::App, map create/update/delete onto SageMaker CreateApp/DescribeApp/DeleteApp, record the logical resource's PhysicalResourceId, and surface a refused underlying create as CREATE_FAILED followed by the rollback.
Not covered by the open issue 20261109T134927Z-cloudformation-sagemaker-stacks-createstack-refuses-15-aws-sagemaker.md: that issue enumerates 15 other AWS::SageMaker::* types (NotebookInstanceLifecycleConfig, Experiment, AIWorkloadConfig, TrialComponent, Action, Artifact, Context, Algorithm, Hub, ModelCard, AppImageConfig, StudioLifecycleConfig, CodeRepository, ModelPackage, FeatureGroup) and its replay key is CreateStack; AWS::SageMaker::App is in none of them and this refusal is on UpdateStack. The report lists this check as neither already filed nor owned.
Traces:   cloudformation__sagemaker.deploy-sagemaker-cfn-app-for-absent-user-profile-rejected (error).

Cause 2 of 2: a template property value that violates the resource schema's maxLength is not caught in property validation — the emulator provisions the resource, fails it in the handler and rolls back, and emits no VALIDATION_ERROR OperationEvent.
Failing check ids: cloudformation__sagemaker.deploy-cfn-sagemaker-model-package-group-description-over-maximum-rejected

AWS:      recorded behavior only for the resource schema; the CloudFormation Smithy model declares DescribeEvents returning `OperationEvents: list<OperationEvent>` where OperationEvent.EventType is an enum including VALIDATION_ERROR and the event carries LogicalResourceId, ValidationName, ValidationStatus (FAILED|SKIPPED), ValidationFailureMode (FAIL|WARN), ValidationStatusReason and ValidationPath. SageMaker's own model bounds the underlying member: CreateModelPackageGroup.ModelPackageGroupDescription targets EntityDescription with @length max 1024. When a template property exceeds the resource schema's maxLength, AWS fails the operation in PROPERTY VALIDATION — before any resource is provisioned — so the stack ends ROLLBACK_COMPLETE with NO resource-level events for that logical id, and DescribeEvents carries exactly one VALIDATION_ERROR OperationEvent: LogicalResourceId = the template's logical id, ValidationName = PROPERTY_VALIDATION, ValidationStatus = FAILED, ValidationFailureMode = FAIL, ValidationPath = /Resources/<LogicalId>/Properties/<PropertyName>, ValidationStatusReason = `#/<PropertyName>: expected maxLength: <schema limit>, actual: <length of the supplied value>`. In that reason the fixed text is `#/`, `: expected maxLength: `, `, actual: `; the variable parts are the property name, the schema's limit and the actual length taken from the request's template.
Emulator: the stack does reach ROLLBACK_COMPLETE, but DescribeEvents yields no OperationEvent with EventType == VALIDATION_ERROR (the projection of the validation members is the empty list), and instead the logical resource is actually provisioned and then torn down — resource events ('Group','CREATE_FAILED') and ('Group','DELETE_COMPLETE') appear where AWS produces none. So both halves diverge: the validation event is missing and the resource lifecycle runs when it should not have started.
Why:     a client diagnosing a refused deployment reads the VALIDATION_ERROR rows of DescribeEvents to learn WHICH property of WHICH resource was wrong and what the limit is; against the emulator it gets a bare ROLLBACK_COMPLETE plus a resource failure, cannot distinguish a template property-schema rejection from a downstream provisioning failure, and any CI gate or console view rendering those rows renders nothing. Worse, the resource is briefly created in the account for a template AWS would never have provisioned.
Fix:      CloudFormation's template/property validation stage and the operation-event store DescribeEvents reads — the validation stage must check each property against its resource-type schema constraints (here the AWS::SageMaker::ModelPackageGroup schema must declare ModelPackageGroupDescription's maxLength of 1024), emit the VALIDATION_ERROR OperationEvent with the members above, and short-circuit before the per-type provisioner runs so no resource event is recorded.
Related but not covering this check: open issue 20261123T150355Z-cloudformation-ec2-iam-sagemaker-an-aws-sagemaker-domain.md describes the same missing-VALIDATION_ERROR shape for an out-of-enum AppNetworkAccessType under the cloudformation__ec2__iam__sagemaker heading; it carries only that check's replay key, concerns the enum rule rather than maxLength, and does not cover the extra divergence that the resource is provisioned here. The report lists this check as neither already filed nor owned.
Traces:   cloudformation__sagemaker.deploy-cfn-sagemaker-model-package-group-description-over-maximum-rejected (mismatch).

## Evidence
Cause 1 — [error] cloudformation__sagemaker.deploy-sagemaker-cfn-app-for-absent-user-profile-rejected:
  File "client.py", line 1094, in _make_api_call
    raise error_class(parsed_response, operation_name)
  botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the UpdateStack operation: Template format error: Unrecognized resource types: [AWS::SageMaker::App]
Expected in AWS: UpdateStack returns 200 with a StackId and the stack reaches a terminal status in which the App resource is CREATE_FAILED with a `Resource handler returned message: "..." (RequestToken: <uuid>, HandlerErrorCode: <code>)` reason (the check parses exactly that template). Actual: HTTP 400 ValidationError at UpdateStack; nothing downstream is reached.

Cause 2 — [mismatch] cloudformation__sagemaker.deploy-cfn-sagemaker-model-package-group-description-over-maximum-rejected:
  File "check_cloudformation__sagemaker_deploy_cfn_sagemaker_model_package_group_description_over_maximum_rejected.py", line 248, in run
    assert got == want, f"the over-long description ended {got!r}, expected {want!r}"
  AssertionError: the over-long description ended ('ROLLBACK_COMPLETE', [], [('Group', 'CREATE_FAILED'), ('Group', 'DELETE_COMPLETE')]), expected ('ROLLBACK_COMPLETE', [('Group', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '#/ModelPackageGroupDescription: expected maxLength: 1024, actual: 1025', '/Resources/Group/Properties/ModelPackageGroupDescription')], [])
The tuple is (stack status, VALIDATION_ERROR validation rows, resource events). The stack status agrees. The validation-row list is empty where AWS has one PROPERTY_VALIDATION row, and the resource-event list has two entries where AWS has none. The logical id 'Group', the 1025-character description and the generated stack/group names are per-run values filling the template; the requirement is the event's presence, its member values and that no resource is provisioned.

## Steps to Reproduce
Cause 1:
1. CreateStack with a template containing an AWS::SageMaker::Domain and an AWS::SageMaker::UserProfile; wait for CREATE_COMPLETE.
2. UpdateStack with the same template plus one AWS::SageMaker::App whose UserProfileName is a name that was never created (and AppType/AppName set).
3. Expected (AWS): 200 + StackId, the App resource reaches CREATE_FAILED with a `Resource handler returned message: "..." (RequestToken: ..., HandlerErrorCode: ...)` ResourceStatusReason, and the stack rolls back. Observed: HTTP 400 ValidationError "Template format error: Unrecognized resource types: [AWS::SageMaker::App]".
4. The same refusal reproduces with a minimal one-resource template: {"Resources":{"App":{"Type":"AWS::SageMaker::App","Properties":{"DomainId":"d-x","UserProfileName":"u","AppType":"JupyterServer","AppName":"default"}}}}.

Cause 2:
1. CreateStack with a template declaring one AWS::SageMaker::ModelPackageGroup whose ModelPackageGroupName is fresh and whose ModelPackageGroupDescription is a 1025-character string (one over the schema's maxLength of 1024).
2. Poll DescribeStacks until terminal — ROLLBACK_COMPLETE, as AWS does.
3. Call cloudformation:DescribeEvents(StackName=<stack id>), page all OperationEvents and keep those with EventType == 'VALIDATION_ERROR'. Expected (AWS): exactly one row with ValidationName=PROPERTY_VALIDATION, ValidationStatus=FAILED, ValidationFailureMode=FAIL, ValidationPath=/Resources/Group/Properties/ModelPackageGroupDescription and ValidationStatusReason="#/ModelPackageGroupDescription: expected maxLength: 1024, actual: 1025". Observed: no such event.
4. Page the stack's resource events for logical id 'Group'. Expected (AWS): none — the operation never reached provisioning. Observed: CREATE_FAILED followed by DELETE_COMPLETE.
5. Re-run the check cloudformation__sagemaker.deploy-cfn-sagemaker-model-package-group-description-over-maximum-rejected.
