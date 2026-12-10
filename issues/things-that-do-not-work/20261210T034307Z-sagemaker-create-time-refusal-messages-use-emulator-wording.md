Issue-Source: trace-sweep-divergence
Issue-Trace: automl-v2-tabular-job-create-stop-describe
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automl-v2-tabular-job-create-stop-describe pipeline-execution-lists-overridden-and-default-parameters processing-job-script-output-and-delete sagemaker-batch-transform-job-scores-csv-with-trained-model sagemaker-feature-group-update-additions-and-online-ttl sagemaker-notebook-instance-stop-then-delete-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|CreateAutoMLJobV2|4xx->4xx|$.Message
Issue-Key: sagemaker|StartPipelineExecution|4xx->4xx|$.message
Issue-Key: sagemaker|CreateProcessingJob|4xx->4xx|$.Message
Issue-Key: sagemaker|CreateTransformJob|4xx->4xx|$.Message
Issue-Key: sagemaker|UpdateFeatureGroup|4xx->4xx|$.message
Issue-Key: sagemaker|CreateNotebookInstance|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker create-time refusal messages use emulator wording instead of AWS's

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAutoMLJobV2

## Description
Six independent net-new root causes under the `sagemaker` service heading: a create/update call is refused with the right HTTP status and the right error code, but the message is the emulator's own sentence rather than AWS's. This issue bundles SIX causes (Cause 1 of 6 ... Cause 6 of 6) and ALL SIX must be closed before submitting. An error message is a requirement, so each one is its own defect in its own handler.

Cause 1 of 6: CreateAutoMLJobV2's duplicate-name refusal.
AWS:      Smithy: CreateAutoMLJobV2 requires AutoMLJobName (@length 1..32, @pattern ^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,31}$) and models ResourceInUse and ResourceLimitExceeded (HTTP 400). The recorded refusal is HTTP 400 with `Message` = `An AutoML job with the name <AutoMLJobName> already exists. Choose a different name.` Fixed text: `An AutoML job with the name ` and ` already exists. Choose a different name.`; the single variable part is the AutoMLJobName taken from the request.
Emulator: same status and code, message `An AutoML job already exists with the name <AutoMLJobName>: AutoMLJobName must be unique to your account and is case insensitive.`
Why:      a client, runbook or SDK wrapper that matches AWS's sentence to recognise "this name is taken, generate another" does not match, so the duplicate-name path is not detected and the retry/rename logic never runs.
Fix:      CreateAutoMLJobV2's handler validation (the duplicate-name guard) must emit AWS's sentence with the request's AutoMLJobName interpolated.
Traces:   automl-v2-tabular-job-create-stop-describe#task#6.

Cause 2 of 6: StartPipelineExecution's refusal for a parameter the pipeline definition does not declare.
AWS:      Smithy: StartPipelineExecution takes PipelineParameters (list of Parameter{Name,Value}) and models ResourceNotFound, ResourceLimitExceeded and ConflictException (HTTP 400); the message is recorded behavior only. Recorded: HTTP 400 with `message` = `Encountered errors when validating the provided pipeline parameters. The following provided parameters are not present in the pipeline definition: [Parameter(name=<Name>, value=<Value>)]. ` Fixed text: the leading sentence, the `[Parameter(name=`, `, value=`, `)]. ` punctuation and the trailing space; the variable parts are the offending parameter's name and value from the request, one `Parameter(...)` element per offending parameter.
Emulator: same status and code, message `PipelineParameters names the parameter <Name>, which the pipeline definition of <pipeline ARN> does not declare`.
Why:      AWS reports the full set of offending parameters with their values in one machine-parseable list; the emulator reports one name and substitutes the pipeline ARN, so a caller that parses the list to repair its parameter set cannot do so and is told about only one problem at a time.
Fix:      StartPipelineExecution's parameter validation — collect every provided parameter absent from the stored definition and render AWS's sentence with one `Parameter(name=..., value=...)` element each.
Traces:   pipeline-execution-lists-overridden-and-default-parameters#task#6.

Cause 3 of 6: CreateProcessingJob's duplicate-name refusal.
AWS:      Smithy: CreateProcessingJob requires ProcessingJobName (@length 1..63) and models ResourceInUse / ResourceLimitExceeded (HTTP 400). Recorded refusal: HTTP 400, `Message` = `Job name must be unique within an AWS account and region, and a job with this name already exists (<processing-job ARN>)`. Fixed text: `Job name must be unique within an AWS account and region, and a job with this name already exists (` and `)`; the variable part is the existing job's ARN (arn:<partition>:sagemaker:<region>:<account>:processing-job/<name>).
Emulator: same status and code, message `Processing job names must be unique within an Amazon Web Services account and Region, and "<name>" already exists.` — different sentence and it names the job rather than its ARN.
Why:      the ARN is what AWS hands back so a caller can describe the colliding job without re-deriving it; a client matching AWS's sentence or extracting the ARN from it gets neither.
Fix:      CreateProcessingJob's handler validation (duplicate-name guard) must emit AWS's sentence with the colliding job's ARN.
Traces:   processing-job-script-output-and-delete#task#9.

Cause 4 of 6: CreateTransformJob's duplicate-name refusal.
AWS:      Smithy: CreateTransformJob requires TransformJobName and models ResourceInUse / ResourceLimitExceeded / ResourceNotFound (HTTP 400). Recorded refusal: HTTP 400, `Message` = `Job name must be unique within an AWS account and region, and a job with this name already exists (<transform-job ARN>)` — the same fixed text as Cause 3, with the transform-job ARN as the variable part.
Emulator: same status and code, message `Transform job names must be unique within an Amazon Web Services account and Amazon Web Services Region: "<transform-job ARN>" already exists.`
Why:      as Cause 3: SageMaker words this collision identically for every job type, and a client that recognises the one sentence across job families sees a different sentence per family here.
Fix:      CreateTransformJob's handler validation — reuse one shared "job name must be unique" message builder so processing, transform and the other job families all emit AWS's single sentence.
Traces:   sagemaker-batch-transform-job-scores-csv-with-trained-model#task#12.

Cause 5 of 6: UpdateFeatureGroup's refusal for a FeatureAdditions entry that already exists.
AWS:      Smithy: UpdateFeatureGroup takes FeatureAdditions (list of FeatureDefinition) and models ResourceNotFound and ResourceLimitExceeded (HTTP 400); the message is recorded behavior only. Recorded: HTTP 400, `message` = `Validation Error: Feature [<FeatureName>] already exists.` Fixed text: `Validation Error: Feature [` and `] already exists.`; the variable part is the offending feature name from the request.
Emulator: same status, message `FeatureAdditions.FeatureName: '<FeatureName>' is already a Feature of FeatureGroup <FeatureGroupName>; each feature name must be unique within a FeatureGroup and features cannot be removed from a feature group.`
Why:      FeatureStore clients that widen a group idempotently branch on AWS's `Validation Error: Feature [...] already exists.` sentence to treat the addition as a no-op; the emulator's sentence does not match, so the widening path fails instead of converging.
Fix:      UpdateFeatureGroup's validation — emit AWS's sentence, bracketing only the offending feature name.
Traces:   sagemaker-feature-group-update-additions-and-online-ttl#task#6.

Cause 6 of 6: CreateNotebookInstance's refusal for DirectInternetAccess=Disabled without network members.
AWS:      Smithy: CreateNotebookInstance takes DirectInternetAccess (enum Enabled/Disabled), SubnetId and SecurityGroups (0..5) as optional members, so the cross-member rule is recorded behavior only, refused as the service-common ValidationException. Recorded: HTTP 400, `message` = `Subnet id and security groups are required when Internet access is not enabled` — entirely fixed text, no variable part.
Emulator: same status and code, message `DirectInternetAccess can only be set to Disabled when a SubnetId is provided.` — it also states a weaker rule, naming only SubnetId where AWS requires both a subnet and security groups.
Why:      a caller repairing the request from the message adds only a SubnetId and is refused again; a caller matching AWS's sentence does not recognise the condition at all.
Fix:      CreateNotebookInstance's input validation — require both SubnetId and SecurityGroups when DirectInternetAccess is Disabled and emit AWS's fixed sentence.
Traces:   sagemaker-notebook-instance-stop-then-delete-lifecycle#task#2 (cluster also covers task#4 of the same fixture).

## Evidence
All six steps replayed with the expected HTTP status and the expected error code; only the message body diverged.

Cause 1 — automl-v2-tabular-job-create-stop-describe#task#6, CreateAutoMLJobV2, 400 vs 400:
  $.Message expected 'An AutoML job with the name sim2real-automl-b530dd2a already exists. Choose a different name.'
  got 'An AutoML job already exists with the name sim2real-automl-b530dd2a: AutoMLJobName must be unique to your account and is case insensitive.'
  (the job name is a per-run value filling the template)

Cause 2 — pipeline-execution-lists-overridden-and-default-parameters#task#6, StartPipelineExecution, 400 vs 400:
  $.message expected 'Encountered errors when validating the provided pipeline parameters. The following provided parameters are not present in the pipeline definition: [Parameter(name=UndeclaredKnob, value=override)]. '
  got 'PipelineParameters names the parameter UndeclaredKnob, which the pipeline definition of arn:aws:sagemaker:<region>:<account>:pipeline/<pipeline> does not declare'

Cause 3 — processing-job-script-output-and-delete#task#9, CreateProcessingJob, 400 vs 400:
  $.Message expected 'Job name must be unique within an AWS account and region, and a job with this name already exists (arn:aws:sagemaker:<region>:<account>:processing-job/<name>)'
  got 'Processing job names must be unique within an Amazon Web Services account and Region, and "<name>" already exists.'

Cause 4 — sagemaker-batch-transform-job-scores-csv-with-trained-model#task#12, CreateTransformJob, 400 vs 400:
  $.Message expected 'Job name must be unique within an AWS account and region, and a job with this name already exists (arn:aws:sagemaker:<region>:<account>:transform-job/<name>)'
  got 'Transform job names must be unique within an Amazon Web Services account and Amazon Web Services Region: "arn:aws:sagemaker:<region>:<account>:transform-job/<name>" already exists.'

Cause 5 — sagemaker-feature-group-update-additions-and-online-ttl#task#6, UpdateFeatureGroup, 400 vs 400:
  $.message expected 'Validation Error: Feature [basket_total] already exists.'
  got "FeatureAdditions.FeatureName: 'basket_total' is already a Feature of FeatureGroup <group>; each feature name must be unique within a FeatureGroup and features cannot be removed from a feature group."

Cause 6 — sagemaker-notebook-instance-stop-then-delete-lifecycle#task#2 (and #task#4), CreateNotebookInstance, 400 vs 400:
  $.message expected 'Subnet id and security groups are required when Internet access is not enabled'
  got 'DirectInternetAccess can only be set to Disabled when a SubnetId is provided.'

## Steps to Reproduce
Cause 1: CreateAutoMLJobV2(AutoMLJobName=J, ...) twice; the second call must be 400 with Message 'An AutoML job with the name J already exists. Choose a different name.'
Cause 2: CreatePipeline with a definition declaring no parameters, then StartPipelineExecution(PipelineParameters=[{Name:'UndeclaredKnob', Value:'override'}]); expect AWS's 'Encountered errors when validating the provided pipeline parameters. ...[Parameter(name=UndeclaredKnob, value=override)]. ' sentence.
Cause 3: CreateProcessingJob(ProcessingJobName=P, ...) twice; the second call must be 400 with 'Job name must be unique within an AWS account and region, and a job with this name already exists (<processing-job ARN>)'.
Cause 4: CreateTransformJob(TransformJobName=T, ...) twice; same expected sentence with the transform-job ARN.
Cause 5: CreateFeatureGroup with feature basket_total, wait for Created, then UpdateFeatureGroup(FeatureAdditions=[{FeatureName:'basket_total', FeatureType:'Fractional'}]); expect 'Validation Error: Feature [basket_total] already exists.'
Cause 6: CreateNotebookInstance(NotebookInstanceName=N, InstanceType='ml.t3.medium', RoleArn=R, DirectInternetAccess='Disabled') with no SubnetId/SecurityGroups; expect 'Subnet id and security groups are required when Internet access is not enabled'.
