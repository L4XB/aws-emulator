Issue-Source: trace-sweep-divergence
Issue-Trace: processing-job-script-output-and-delete
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: processing-job-script-output-and-delete sagemaker-batch-transform-job-scores-csv-with-trained-model sagemaker-image-version-alias-listing sagemaker-image-version-create-list-delete sagemaker-image-version-listing-order-and-pages sagemaker-image-version-update-metadata-and-aliases sagemaker-inference-component-create-invoke-delete sagemaker-job-schema-version-describe-relations sagemaker-training-job-listed-by-name-and-status sagemaker-tuning-job-stop-and-describe training-job-delete-after-stop
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeProcessingJob|2xx->2xx|$.ProcessingInputs[*].AppManaged
Issue-Key: sagemaker|DescribeProcessingJob|2xx->2xx|$.ProcessingOutputConfig.Outputs[*].AppManaged
Issue-Key: sagemaker|DescribeTransformJob|2xx->2xx|$.DataProcessing
Issue-Key: sagemaker|DescribeTransformJob|2xx->2xx|$.TransformOutput.KmsKeyId
Issue-Key: sagemaker|DescribeInferenceComponent|2xx->2xx|$.RuntimeConfig.PlacementStatus
Issue-Key: sagemaker|DescribeJobSchemaVersion|2xx->2xx|$.JobConfigSchema
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.ImageMetadata.ImageType
Issue-Key: sagemaker|ListTrainingJobs|2xx->2xx|$.NextToken
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.ConsumedResources
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TrainingJobDefinition.AlgorithmSpecification.MetricDefinitions
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TrainingJobDefinition.EnableInterContainerTrafficEncryption
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TrainingJobDefinition.EnableManagedSpotTraining
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TrainingJobDefinition.EnableNetworkIsolation
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TrainingJobDefinition.InputDataConfig[*].EnableFFM
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TrainingJobDefinition.OutputDataConfig.DisableModelUpload
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TrainingJobDefinition.OutputDataConfig.RemoveJobNameFromS3OutputPath
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TrainingJobDefinition.ResourceConfig.UseReservedCapacity
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TrainingJobDefinition.StaticHyperParameters._tuning_objective_metric
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.FinalMetricDataList
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.SecondaryStatusTransitions[*]
Issue-Related: 20261210T034307Z-sagemaker-update-operations-are-accepted-but-never-change.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 8c49cb5ed2a6d75ccd59c114048a32448fe32d3c

# SageMaker job and image describes omit modeled members and documented defaults

> _Note: this issue was identified against the code base at commit `8c49cb5ed2a6d75ccd59c114048a32448fe32d3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeProcessingJob

## Description
Nine independent net-new root causes under the `sagemaker` service heading: a 200 response is missing members the Smithy model declares, or reports a value the recording contradicts. This issue bundles NINE causes (Cause 1 of 9 ... Cause 9 of 9) and ALL NINE must be closed before submitting.

Cause 1 of 9: DescribeProcessingJob omits the AppManaged flags on inputs and outputs.
AWS:      Smithy: ProcessingInput.AppManaged and ProcessingOutput.AppManaged are booleans whose documentation states "When False (default), input/output operations are managed by Amazon SageMaker" — so AWS reports the member with its default value rather than omitting it, and the recording confirms False on both.
Emulator: both members are absent from the describe.
Why:      AppManaged is what tells a caller whether SageMaker or the application performs the S3 transfer; with the member missing, a client that branches on it (or that round-trips a describe back into a create) has to guess the semantics of its own job.
Fix:      DescribeProcessingJob's serializer / processing-job state must emit AppManaged (defaulting to false) on every ProcessingInput and ProcessingOutput.
Traces:   processing-job-script-output-and-delete#task#6.

Cause 2 of 9: DescribeTransformJob omits DataProcessing and TransformOutput.KmsKeyId.
AWS:      Smithy: DescribeTransformJob declares DataProcessing (InputFilter / OutputFilter / JoinSource, whose documented defaults are '$', '$' and None) and TransformOutput.KmsKeyId. Recorded AWS reports DataProcessing={'InputFilter':'$','JoinSource':'None','OutputFilter':'$'} and TransformOutput.KmsKeyId='' for a job created without either.
Emulator: both members are absent.
Why:      a client reading DataProcessing to learn how input and output are joined sees nothing and cannot distinguish "defaults apply" from "not supported"; the empty KmsKeyId is likewise how AWS states "no CMK", which the emulator does not say.
Fix:      DescribeTransformJob's serializer / transform-job state must materialise the documented DataProcessing defaults and emit KmsKeyId.
Traces:   sagemaker-batch-transform-job-scores-csv-with-trained-model#task#10.

Cause 3 of 9: DescribeImageVersion omits ContainerImage, Horovod, OverrideAliasImageVersion and SociImage.
AWS:      Smithy: DescribeImageVersion's output declares ContainerImage (ImageContainerImage, @length 1..255) and Horovod (boolean); the recording also reports OverrideAliasImageVersion=false and SociImage=false. Recorded AWS reports the resolved `<registry>/<repo>@sha256:<digest>` container image plus all three booleans as false.
Emulator: all four are absent.
Why:      ContainerImage is the immutable digest-pinned reference the version actually runs; without it a client cannot pin or verify what it deployed, and the three booleans are capability flags whose absence is indistinguishable from false-but-unsupported.
Fix:      image-version state must record the resolved container image at create time and the describe serializer must emit it with the boolean flags.
Traces:   sagemaker-image-version-alias-listing#task#14 (cluster also covers sagemaker-image-version-create-list-delete#task#16, sagemaker-image-version-listing-order-and-pages#task#14 and #task#16, sagemaker-image-version-update-metadata-and-aliases#task#14 and sagemaker-image-version-alias-listing#task#16).

Cause 4 of 9: DescribeInferenceComponent omits RuntimeConfig.PlacementStatus.
AWS:      Smithy: DescribeInferenceComponent's RuntimeConfig (InferenceComponentRuntimeConfigSummary) carries PlacementStatus with CurrentCopyCount and InstanceType. Recorded AWS reports [{'CurrentCopyCount': 1, 'InstanceType': '<the endpoint's instance type>'}] for an InService component with one copy.
Emulator: the member is absent.
Why:      PlacementStatus is how a client sees where and how many copies of the component are actually running — the signal autoscaling and capacity checks key off; with it missing a client cannot confirm its component was placed at all.
Fix:      inference-component state / the describe serializer must report placement per instance type with the current copy count.
Traces:   sagemaker-inference-component-create-invoke-delete#task#15 (cluster also covers task#17).

Cause 5 of 9: DescribeJobSchemaVersion serves a different JobConfigSchema than the recording.
AWS:      recorded behavior only: the recording asserts the member's shape for the AgentRFT job category rather than a literal document, i.e. the published schema is a service-owned artifact, not an emulator-authored one.
Emulator: serves a hand-written JSON-Schema draft-07 object with exactly five object properties (AgentConfig, InputDataConfig, ModelPackageConfig, OutputDataConfig, TrainingConfig), all required, additionalProperties=false — which fails the recorded shape.
Why:      clients validate a job request against this schema before submitting it; an emulator-authored stand-in either rejects valid configurations or accepts invalid ones, so the preflight validation is worthless and diverges from what the service will accept.
Fix:      job-schema-version state must serve the recorded service schema for the category/version rather than a locally authored placeholder.
Traces:   sagemaker-job-schema-version-describe-relations#task#3.

Cause 6 of 9: DescribeTrainingJob omits ImageMetadata.ImageType.
AWS:      recorded behavior only for the member's value: the recording reports ImageMetadata.ImageType='MLFramework' for a job whose training image is a framework image.
Emulator: the member is absent.
Why:      ImageType is how a client tells a framework image from a built-in algorithm or a BYO container, which drives how it interprets hyperparameters and metrics; absent, that classification is unavailable.
Fix:      training-job state must classify the resolved training image and the describe serializer must emit ImageMetadata.ImageType.
Traces:   sagemaker-training-job-listed-by-name-and-status#task#6.

Cause 7 of 9: ListTrainingJobs omits NextToken.
AWS:      Smithy: ListTrainingJobs is @paginated with outputToken NextToken, and the output declares NextToken (@length 0..8192). Recorded AWS returns a NextToken on this listing.
Emulator: the member is absent.
Why:      a paginating client stops after the first page and silently under-reports; against AWS the same code walks every page. Jobs beyond the first page are invisible.
Fix:      ListTrainingJobs' handler must mint and return a NextToken whenever more results remain (and accept it on input).
Traces:   sagemaker-training-job-listed-by-name-and-status#task#7.

Cause 8 of 9: DescribeHyperParameterTuningJob omits ConsumedResources and the training-job definition's declared members and defaults.
AWS:      Smithy: the output declares ConsumedResources (HyperParameterTuningJobConsumedResources, carrying RuntimeInSeconds and BillableTimeInSeconds) and TrainingJobDefinition (HyperParameterTrainingJobDefinition). Recorded AWS reports ConsumedResources, the definition's AlgorithmSpecification.MetricDefinitions, EnableInterContainerTrafficEncryption, EnableManagedSpotTraining, EnableNetworkIsolation, InputDataConfig[].EnableFFM, OutputDataConfig.DisableModelUpload, OutputDataConfig.RemoveJobNameFromS3OutputPath, ResourceConfig.UseReservedCapacity and the injected StaticHyperParameters._tuning_objective_metric.
Emulator: all of those are absent from the 200 response.
Why:      ConsumedResources is the billing/runtime signal an operator reads; the built-in algorithm's MetricDefinitions are what the tuner matches objective metrics against; and _tuning_objective_metric is the hyperparameter SageMaker injects so the training container knows what to optimise. A client reproducing a tuning job from a describe loses all of it.
Fix:      tuning-job state / the describe serializer must materialise the algorithm's metric definitions and the boolean defaults, inject _tuning_objective_metric into StaticHyperParameters, and report ConsumedResources.
Traces:   sagemaker-tuning-job-stop-and-describe#task#8.

Cause 9 of 9: DescribeTrainingJob reports the wrong SecondaryStatusTransitions sequence and omits FinalMetricDataList.
AWS:      Smithy: SecondaryStatusTransition carries Status, StartTime, EndTime and StatusMessage, and the SecondaryStatus enum documents the Stopping -> Stopped progression; DescribeTrainingJob also declares FinalMetricDataList. Recorded AWS reports THREE transitions for a stopped job — Starting ('Starting the training job'), Stopping ('Stopping the training job') and Stopped ('Training job stopped') — and FinalMetricDataList=[] for a job with no metrics.
Emulator: reports only TWO transitions, Starting ('Starting the training job.') and Stopped ('The training job has stopped.'), skipping the Stopping state entirely, wording both messages differently, and omits FinalMetricDataList.
Why:      the transition list is how a client reconstructs a job's timeline and distinguishes "stop requested" from "stopped"; a consumer that reads the Stopping entry to measure shutdown latency finds no such entry, and the status messages (which AWS fixes per transition) do not match. An absent FinalMetricDataList is also not the same as an empty one for a client that iterates it.
Fix:      training-job state must record a Stopping transition between Starting and Stopped with AWS's per-transition StatusMessage text, and the serializer must emit FinalMetricDataList as an empty list when no metrics were emitted.
Traces:   training-job-delete-after-stop#task#8.

## Evidence
Cause 1 — processing-job-script-output-and-delete#task#6, DescribeProcessingJob, 200 vs 200:
  $.ProcessingInputs[0].AppManaged and $.ProcessingOutputConfig.Outputs[0].AppManaged expected False, got None.

Cause 2 — sagemaker-batch-transform-job-scores-csv-with-trained-model#task#10, DescribeTransformJob, 200 vs 200:
  $.DataProcessing expected {'InputFilter': '$', 'JoinSource': 'None', 'OutputFilter': '$'}, got None; $.TransformOutput.KmsKeyId expected '', got None.

Cause 3 — sagemaker-image-version-alias-listing#task#14, DescribeImageVersion, 200 vs 200:
  $.ContainerImage expected '<registry>/<repo>@sha256:<digest>', got None; $.Horovod, $.OverrideAliasImageVersion and $.SociImage expected False, got None. Six affected steps across four fixtures.

Cause 4 — sagemaker-inference-component-create-invoke-delete#task#15 (and #task#17), DescribeInferenceComponent, 200 vs 200:
  $.RuntimeConfig.PlacementStatus expected [{'CurrentCopyCount': 1, 'InstanceType': 'ml.m5.large'}], got None.

Cause 5 — sagemaker-job-schema-version-describe-relations#task#3, DescribeJobSchemaVersion, 200 vs 200:
  $.JobConfigSchema failed its shape assertion; the emulator served '{"$schema":"http://json-schema.org/draft-07/schema#","type":"object","properties":{"AgentConfig":{...},"InputDataConfig":{...},"ModelPackageConfig":{...},"OutputDataConfig":{...},"TrainingConfig":{...}},"required":[...],"additionalProperties":false}'.

Cause 6 — sagemaker-training-job-listed-by-name-and-status#task#6, DescribeTrainingJob, 200 vs 200:
  $.ImageMetadata.ImageType expected 'MLFramework', got None.

Cause 7 — sagemaker-training-job-listed-by-name-and-status#task#7, ListTrainingJobs, 200 vs 200:
  $.NextToken expected present (shaped), got None.

Cause 8 — sagemaker-tuning-job-stop-and-describe#task#8, DescribeHyperParameterTuningJob, 200 vs 200:
  $.ConsumedResources expected {'BillableTimeInSeconds': <n>, 'RuntimeInSeconds': <n>}, got None; $.TrainingJobDefinition.AlgorithmSpecification.MetricDefinitions expected the built-in algorithm's metric list, got None; EnableInterContainerTrafficEncryption, EnableManagedSpotTraining, EnableNetworkIsolation, InputDataConfig[0].EnableFFM, InputDataConfig[1].EnableFFM, OutputDataConfig.DisableModelUpload, OutputDataConfig.RemoveJobNameFromS3OutputPath, ResourceConfig.UseReservedCapacity and StaticHyperParameters._tuning_objective_metric all missing.

Cause 9 — training-job-delete-after-stop#task#8, DescribeTrainingJob, 200 vs 200:
  $.FinalMetricDataList expected [], got None.
  transitions expected [Starting 'Starting the training job', Stopping 'Stopping the training job', Stopped 'Training job stopped'];
  got [Starting 'Starting the training job.', Stopped 'The training job has stopped.'] — the Stopping entry is missing and both messages differ (timestamps are per-run values and are not part of the requirement).

## Steps to Reproduce
Cause 1: CreateProcessingJob with one S3 input and one S3 output, then DescribeProcessingJob — AppManaged must be false on both.
Cause 2: CreateTransformJob without DataProcessing and without a KMS key, then DescribeTransformJob — DataProcessing must report InputFilter '$', OutputFilter '$', JoinSource 'None', and TransformOutput.KmsKeyId must be present ('').
Cause 3: CreateImage + CreateImageVersion from an ECR image, then DescribeImageVersion — ContainerImage (digest-pinned), Horovod, OverrideAliasImageVersion and SociImage must all be present.
Cause 4: create a model + an inference-component endpoint, CreateInferenceComponent with one copy, wait InService, DescribeInferenceComponent — RuntimeConfig.PlacementStatus must report the copy count per instance type.
Cause 5: DescribeJobSchemaVersion for the AgentRFT category's published version and compare JobConfigSchema with the service-published schema.
Cause 6: CreateTrainingJob with a framework training image, wait Completed, DescribeTrainingJob — ImageMetadata.ImageType must be 'MLFramework'.
Cause 7: create more training jobs than one page holds and call ListTrainingJobs with a MaxResults smaller than the total — NextToken must come back.
Cause 8: CreateHyperParameterTuningJob with a built-in algorithm image and one training-job definition, stop it, DescribeHyperParameterTuningJob — ConsumedResources, the definition's MetricDefinitions, the boolean defaults and StaticHyperParameters._tuning_objective_metric must all be present.
Cause 9: CreateTrainingJob, StopTrainingJob, wait Stopped, DescribeTrainingJob — SecondaryStatusTransitions must be Starting / Stopping / Stopped with AWS's status messages and FinalMetricDataList must be [].
