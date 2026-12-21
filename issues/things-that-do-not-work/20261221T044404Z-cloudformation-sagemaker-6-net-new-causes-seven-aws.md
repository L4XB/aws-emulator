Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__sagemaker.deploy-cfn-sagemaker-extension-on-hyperpod-cluster-read-back-then-gone cloudformation__sagemaker.deploy-sagemaker-cfn-app-read-back-retagged-dropped-then-gone cloudformation__sagemaker.deploy-sagemaker-cfn-hyperpod-cluster-duplicate-name-rejected-original-untouched cloudformation__sagemaker.deploy-sagemaker-cfn-hyperpod-cluster-read-back-tags-updated-then-gone cloudformation__sagemaker.deploy-sagemaker-cfn-image-version-of-own-ecr-image-read-back-then-gone cloudformation__sagemaker.deploy-sagemaker-cfn-project-duplicate-name-rejected-leaving-the-first cloudformation__sagemaker.deploy-sagemaker-cfn-project-s3-template-launches-child-stack-then-gone cloudformation__sagemaker.deploy-sagemaker-mlflow-app-name-outside-pattern-rejected-and-rolled-back cloudformation__sagemaker.deploy-sagemaker-mlflow-app-stack-read-back-updated-in-place-then-gone cloudformation__sagemaker.deploy-sagemaker-mlflow-tracking-server-read-back-retagged-in-place-then-gone cloudformation__sagemaker.cfn-sagemaker-experiment-duplicate-name-rejected-leaving-the-original cloudformation__sagemaker.deploy-sagemaker-featuregroup-eventtimefeaturename-not-in-definitions-rejected-and-rolled-back cloudformation__sagemaker.deploy-sagemaker-cfn-model-package-in-group-read-back-then-gone cloudformation__sagemaker.deploy-sagemaker-featuregroup-and-pipeline-round-trip-and-delete cloudformation__sagemaker.deploy-sagemaker-cfn-config-resources-read-back-then-gone
Issue-Key: cloudformation__sagemaker|CreateStack|ValidationError
Issue-Key: cloudformation__sagemaker.cfn-sagemaker-experiment-duplicate-name-rejected-leaving-the-original|run#19|AssertionError|assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
Issue-Key: cloudformation__sagemaker.deploy-sagemaker-featuregroup-eventtimefeaturename-not-in-definitions-rejected-and-rolled-back|run#9|AssertionError|assert got == _REJECTED, f"expected the masked failure reason {_REJECTED!r}, got {got!r}"
Issue-Key: cloudformation__sagemaker.deploy-sagemaker-cfn-model-package-in-group-read-back-then-gone|run#17|AssertionError|assert groups == [outputs["GroupRef"]], f"ListModelPackageGroups found {groups!r}"
Issue-Key: cloudformation__sagemaker|DescribePipeline|ResourceNotFound
Issue-Key: cloudformation__sagemaker.deploy-sagemaker-cfn-config-resources-read-back-then-gone|run#21|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.sagemaker#SageMaker
Issue-Commit: b106e0f694d4db3965c91fc98da43ffb6f656526

# cloudformation__sagemaker: 6 net-new causes — seven AWS::SageMaker::* resource types are unregistered, plus wrong handler reasons, a wrong Ref and two resources that never provision

> _Note: this issue was identified against the code base at commit `b106e0f694d4db3965c91fc98da43ffb6f656526`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Six independent root causes in the CloudFormation provisioning of AWS::SageMaker::* resources, all under the behavioral suite's `cloudformation__sagemaker` service. Close ALL SIX before submitting; each cause lists the failing check ids it is grounded in.

The open issue 20261221T000250Z-cloudformation-iam-sagemaker-cloudformation-the-aws-sagemaker-image-create-failed-handler.md concerns the AWS::SageMaker::Image CREATE_FAILED reason only; it does not cover any cause below.

--- Cause 1 of 6: CloudFormation's resource-type registry knows none of AWS::SageMaker::App, ::Cluster, ::Extension, ::ImageVersion, ::MlflowApp, ::MlflowTrackingServer, ::Project ---
AWS: these are public, registered CloudFormation resource types; CreateStack accepts a template declaring them and provisions them through SageMaker (the SageMaker service itself is bootstrapped here and serves the corresponding Create/Describe/Delete operations). Recorded behavior only for the stack outcome: CreateStack returns 200 with a StackId and the stack settles CREATE_COMPLETE.
Emulator: CreateStack is refused 400 ValidationError with message `Template format error: Unrecognized resource types: [AWS::SageMaker::App]` — fixed text `Template format error: Unrecognized resource types: [` + the type names the template declared + `]`; the recorded runs show one name per failing check (App, Cluster, Extension, ImageVersion, MlflowApp, MlflowTrackingServer, Project).
Why: a client cannot provision a Studio app, a HyperPod cluster, a cluster extension, an image version, an MLflow app, an MLflow tracking server or a SageMaker project from CloudFormation at all; every template naming one is refused before any resource is created.
Fix: CloudFormation's resource-type registry (the table of registered AWS::* types the template parser validates against) plus a provisioning handler per type.
Traces: cloudformation__sagemaker.deploy-sagemaker-cfn-app-read-back-retagged-dropped-then-gone; .deploy-sagemaker-cfn-hyperpod-cluster-duplicate-name-rejected-original-untouched; .deploy-sagemaker-cfn-hyperpod-cluster-read-back-tags-updated-then-gone; .deploy-cfn-sagemaker-extension-on-hyperpod-cluster-read-back-then-gone; .deploy-sagemaker-cfn-image-version-of-own-ecr-image-read-back-then-gone; .deploy-sagemaker-mlflow-app-name-outside-pattern-rejected-and-rolled-back; .deploy-sagemaker-mlflow-app-stack-read-back-updated-in-place-then-gone; .deploy-sagemaker-mlflow-tracking-server-read-back-retagged-in-place-then-gone; .deploy-sagemaker-cfn-project-duplicate-name-rejected-leaving-the-first; .deploy-sagemaker-cfn-project-s3-template-launches-child-stack-then-gone

--- Cause 2 of 6: the AWS::SageMaker::Experiment CREATE_FAILED reason and HandlerErrorCode for a name already in use ---
AWS: recorded behavior only — when a stack declares an Experiment whose ExperimentName is already taken, the resource's CREATE_FAILED row carries reason `Resource "<name>" already exists` with HandlerErrorCode `AlreadyExists`. Fixed text: `Resource "` ... `" already exists`; the one variable part is the ExperimentName taken from the template (`<name>` in the masked recording). Smithy: CreateExperiment.ExperimentName is ExperimentEntityName, @length 1..120, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,119}$; the operation models only ResourceLimitExceeded, so the already-exists mapping is the handler's, not a modeled service error.
Emulator: the CREATE_FAILED row reads `Experiment names must be unique within an AWS account and region. Experiment with name (<name>) already exists.` with HandlerErrorCode `InvalidRequest` — it relays SageMaker's own sentence and classifies the failure as a bad request instead of an already-existing resource.
Why: a client that keys retry/import logic off HandlerErrorCode == AlreadyExists (the documented signal that the physical resource is already there) sees InvalidRequest and treats a name collision as a malformed template.
Fix: the AWS::SageMaker::Experiment create handler's error mapping (service error -> handler reason + HandlerErrorCode).
Traces: cloudformation__sagemaker.cfn-sagemaker-experiment-duplicate-name-rejected-leaving-the-original

--- Cause 3 of 6: the AWS::SageMaker::FeatureGroup rollback reason for an EventTimeFeatureName not among the FeatureDefinitions ---
AWS: recorded behavior only — the CREATE_FAILED reason is `Invalid request provided: Validation Error: EventTimeFeatureName is not found in names of FeatureDefinitions.` with HandlerErrorCode `InvalidRequest`. The whole sentence is fixed text: AWS names the member, not the offending value. Smithy: CreateFeatureGroup requires EventTimeFeatureName (FeatureName, @length 1..64) and FeatureDefinitions, and models ResourceInUse / ResourceLimitExceeded only, so this refusal is the validation AWS applies before the create.
Emulator: the reason is `EventTimeFeatureName: '<value>' is not one of the FeatureDefinitions' names.` (HandlerErrorCode InvalidRequest is correct) — emulator wording that echoes the request's EventTimeFeatureName instead of AWS's fixed sentence.
Why: a client matching the documented refusal text (or surfacing it to an operator) sees a different sentence for the same validation failure.
Fix: the validation of AWS::SageMaker::FeatureGroup / CreateFeatureGroup's EventTimeFeatureName — its message text.
Traces: cloudformation__sagemaker.deploy-sagemaker-featuregroup-eventtimefeaturename-not-in-definitions-rejected-and-rolled-back

--- Cause 4 of 6: Ref of AWS::SageMaker::ModelPackageGroup is not the group ARN ---
AWS: recorded behavior only — Ref on an AWS::SageMaker::ModelPackageGroup resolves to the group's ModelPackageGroupArn, the same value an independent ListModelPackageGroups reports in ModelPackageGroupSummaryList[].ModelPackageGroupArn for that ModelPackageGroupName.
Emulator: the stack output built from {"Ref": "ModelGroup"} does not equal the ARN ListModelPackageGroups reports for the same group; the recorded run shows ListModelPackageGroups returning a well-formed `arn:aws:sagemaker:<region>:<account>:model-package-group/<name>` while the Ref output differs (the check compares the two and fails on the Ref side).
Why: a template that passes Ref of a model package group into another resource or an output hands a value SageMaker will not resolve as a group ARN.
Fix: the AWS::SageMaker::ModelPackageGroup handler's primary identifier / Ref projection.
Traces: cloudformation__sagemaker.deploy-sagemaker-cfn-model-package-in-group-read-back-then-gone

--- Cause 5 of 6: an AWS::SageMaker::Pipeline resource reaches CREATE_COMPLETE but no pipeline exists ---
AWS: the handler calls CreatePipeline, and once the stack is CREATE_COMPLETE, DescribePipeline answers 200 for the declared PipelineName with PipelineName, RoleArn and the declared PipelineDefinition. Smithy: DescribePipeline.PipelineName is PipelineNameOrArn and the operation models ResourceNotFound (400) only for a pipeline that does not exist; CreatePipeline returns PipelineArn matching ^arn:aws[a-z\-]*:sagemaker:[a-z0-9\-]*:([0-9]{12}|aws):pipeline/.
Emulator: the stack settles CREATE_COMPLETE and Ref resolves to the PipelineName, but the immediately following DescribePipeline is refused 400 ResourceNotFound with message `Pipeline '<pipeline arn>' does not exist.` — the stack reports a resource SageMaker never received.
Why: the stack claims success while nothing is provisioned, so every later read, update or execution of that pipeline fails and the delete is a no-op.
Fix: the AWS::SageMaker::Pipeline create handler — it must perform the CreatePipeline write against SageMaker state before reporting CREATE_COMPLETE.
Traces: cloudformation__sagemaker.deploy-sagemaker-featuregroup-and-pipeline-round-trip-and-delete

--- Cause 6 of 6: AWS::SageMaker::StudioLifecycleConfig fails to create, rolling back its whole stack ---
AWS: recorded behavior only — a stack declaring AppImageConfig, ModelCard, ModelPackageGroup, StudioLifecycleConfig, CodeRepository and Hub together settles CREATE_COMPLETE, every resource CREATE_COMPLETE.
Emulator: StudioLifecycleConfig goes CREATE_FAILED while the five sibling resources reach CREATE_COMPLETE, so the stack ends ROLLBACK_COMPLETE and every resource is deleted again (recorded rows: ('StudioLifecycleConfig', 'CREATE_FAILED') followed by DELETE_COMPLETE for the siblings and ROLLBACK_COMPLETE for the stack).
Why: no stack can carry a Studio lifecycle configuration; its presence destroys the rest of the stack with it.
Fix: the AWS::SageMaker::StudioLifecycleConfig create handler (and, if it is the cause, the CreateStudioLifecycleConfig state it writes).
Traces: cloudformation__sagemaker.deploy-sagemaker-cfn-config-resources-read-back-then-gone

## Evidence
Cause 1 (10 checks), e.g. deploy-sagemaker-cfn-app-read-back-retagged-dropped-then-gone:
  Expected: CreateStack 200, stack CREATE_COMPLETE.
  Actual:   botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::SageMaker::App]
  Same refusal with [AWS::SageMaker::Cluster] (2 checks), [AWS::SageMaker::Extension], [AWS::SageMaker::ImageVersion], [AWS::SageMaker::MlflowApp] (2 checks), [AWS::SageMaker::MlflowTrackingServer], [AWS::SageMaker::Project] (2 checks).

Cause 2 (cfn-sagemaker-experiment-duplicate-name-rejected-leaving-the-original):
  AssertionError: handler reason ('Experiment names must be unique within an AWS account and region. Experiment with name (<name>) already exists.', 'InvalidRequest'), expected ('Resource "<name>" already exists', 'AlreadyExists')

Cause 3 (deploy-sagemaker-featuregroup-eventtimefeaturename-not-in-definitions-rejected-and-rolled-back):
  AssertionError: expected the masked failure reason ('Invalid request provided: Validation Error: EventTimeFeatureName is not found in names of FeatureDefinitions.', 'InvalidRequest'), got ("EventTimeFeatureName: 'not-a-declared-feature' is not one of the FeatureDefinitions' names.", 'InvalidRequest')

Cause 4 (deploy-sagemaker-cfn-model-package-in-group-read-back-then-gone):
  assert groups == [outputs["GroupRef"]]  ->  AssertionError: ListModelPackageGroups found ['arn:aws:sagemaker:us-west-2:<account>:model-package-group/<group-name>']  (the Ref output is a different value)

Cause 5 (deploy-sagemaker-featuregroup-and-pipeline-round-trip-and-delete):
  Stack settled CREATE_COMPLETE, then:
  botocore.errorfactory.ResourceNotFound: An error occurred (ResourceNotFound) when calling the DescribePipeline operation: Pipeline 'arn:aws:sagemaker:us-west-2:<account>:pipeline/<pipeline-name>' does not exist.

Cause 6 (deploy-sagemaker-cfn-config-resources-read-back-then-gone):
  AssertionError: stack ended 'ROLLBACK_COMPLETE': [('AppImageConfig','CREATE_COMPLETE'), ('Card','CREATE_COMPLETE'), ('ModelGroup','CREATE_COMPLETE'), ('StudioLifecycleConfig','CREATE_FAILED'), ('CodeRepository','CREATE_COMPLETE'), ('Hub','CREATE_COMPLETE'), ... ('<stack-name>','ROLLBACK_COMPLETE')]
  Expected: CREATE_COMPLETE.

## Steps to Reproduce
Replay the behavioral suite and re-run the 15 checks listed in trace_ids (all under the report heading `### cloudformation__sagemaker`).

Cause 1: CreateStack with a template whose Resources declare any of AWS::SageMaker::App, ::Cluster, ::Extension, ::ImageVersion, ::MlflowApp, ::MlflowTrackingServer, ::Project; observe the 400 ValidationError 'Template format error: Unrecognized resource types: [...]' instead of a StackId and CREATE_COMPLETE.
Cause 2: CreateExperiment (or a stack with AWS::SageMaker::Experiment) for a name, then deploy a second stack declaring an Experiment with the same ExperimentName; read the failing resource's DescribeStackEvents ResourceStatusReason and HandlerErrorCode.
Cause 3: Deploy a stack with AWS::SageMaker::FeatureGroup whose EventTimeFeatureName is not one of the FeatureDefinitions' FeatureNames; read the CREATE_FAILED reason.
Cause 4: Deploy a stack with AWS::SageMaker::ModelPackageGroup and an Output {"Ref": "<group logical id>"}; compare that output to ModelPackageGroupArn from ListModelPackageGroups(NameContains=<name>).
Cause 5: Deploy a stack with AWS::SageMaker::Pipeline (PipelineName, PipelineDefinition, RoleArn); after CREATE_COMPLETE call DescribePipeline(PipelineName=<name>).
Cause 6: Deploy one stack declaring AWS::SageMaker::AppImageConfig, ::ModelCard, ::ModelPackageGroup, ::StudioLifecycleConfig, ::CodeRepository and ::Hub together and poll DescribeStacks/DescribeStackEvents.
