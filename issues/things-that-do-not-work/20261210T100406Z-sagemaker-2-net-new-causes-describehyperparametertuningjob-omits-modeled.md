Issue-Source: trace-sweep-divergence
Issue-Trace: tuning-job-lists-its-training-jobs
Issue-Step: task#6
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: tuning-job-lists-its-training-jobs studio-domain-user-presigned-url-lifecycle
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.HyperParameterTuningJobConfig.ParameterRanges.IntegerParameterRanges[*].ScalingType
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TuningJobCompletionDetails
Issue-Key: sagemaker|DescribeHyperParameterTuningJob|2xx->2xx|$.TuningJobCompletionReason
Issue-Key: sagemaker|CreatePresignedDomainUrl|2xx->2xx|$.AuthorizedUrl
Issue-Related: 20261210T034307Z-sagemaker-job-and-image-describes-omit-modeled-members.md
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: f2e44f28fdf6f078136999ce82c538ed10b7b55e

# sagemaker: 2 net-new causes — DescribeHyperParameterTuningJob omits modeled members and CreatePresignedDomainUrl's AuthorizedUrl is not an AWS-form Studio URL

> _Note: this issue was identified against the code base at commit `f2e44f28fdf6f078136999ce82c538ed10b7b55e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeHyperParameterTuningJob

## Description
Two net-new wire divergences in the sagemaker emulator. Both are 200-status responses whose BODY diverges from AWS: a describe that drops modeled members and documented defaults, and a presigned-URL mint whose returned URL is not of AWS's form. A fixer must close BOTH causes before submitting.

Cause 1 of 2 — DescribeHyperParameterTuningJob drops modeled output members, nested documented defaults and the echo of the tuning job's own definition (fixture tuning-job-lists-its-training-jobs, step task#6).
AWS: Smithy DescribeHyperParameterTuningJobResponse models TuningJobCompletionDetails -> HyperParameterTuningJobCompletionDetails and ConsumedResources -> HyperParameterTuningJobConsumedResources (member RuntimeInSeconds), and echoes the job's HyperParameterTuningJobConfig and TrainingJobDefinition (HyperParameterTrainingJobDefinition) as they were supplied to CreateHyperParameterTuningJob. Within that echo, HyperParameterAlgorithmSpecification.MetricDefinitions (MetricDefinitionList, @length max 40) and IntegerParameterRange.ScalingType (HyperParameterScalingType enum, AWS reports the effective scale, 'Auto' when the request did not state one) are modeled members, and AWS reports the boolean settings it resolved for the training definition (EnableInterContainerTrafficEncryption, EnableManagedSpotTraining, EnableNetworkIsolation, OutputDataConfig.DisableModelUpload / RemoveJobNameFromS3OutputPath, ResourceConfig.UseReservedCapacity, InputDataConfig[].EnableFFM) rather than omitting them, plus the tuning-managed static hyperparameter _tuning_objective_metric it injects into StaticHyperParameters. For ConsumedResources.BillableTimeInSeconds and the per-member default values the recording shows, this is recorded behavior only.
Emulator: the response is HTTP 200 but ConsumedResources is absent entirely, TuningJobCompletionDetails and TuningJobCompletionReason are absent, TrainingJobDefinition.AlgorithmSpecification.MetricDefinitions is absent (the whole list of ~40 built-in algorithm metric definitions the create request carried is dropped), HyperParameterTuningJobConfig.ParameterRanges.IntegerParameterRanges[0].ScalingType is absent where AWS reports 'Auto', every boolean listed above is absent instead of being reported with its resolved value, and StaticHyperParameters does not contain _tuning_objective_metric.
Why: a client that reads the describe to learn what a tuning job consumed, why it completed, which metrics its training jobs emit or how the search space was scaled gets None for all of it, so SDK code that dereferences ConsumedResources.RuntimeInSeconds, iterates MetricDefinitions or branches on ScalingType / the boolean settings fails or silently takes the wrong branch against the emulator while it works against AWS. Because the omitted members include the echo of the request, the emulator also loses the ability to round-trip a tuning job definition.
Fix: the DescribeHyperParameterTuningJob handler and its response serializer in the sagemaker service crate, plus the state the create path stores: persist the full HyperParameterTuningJobConfig and HyperParameterTrainingJobDefinition supplied at create time (including MetricDefinitions and the injected _tuning_objective_metric), resolve and store the defaults for ScalingType and the training-definition booleans, and populate ConsumedResources / TuningJobCompletionDetails / TuningJobCompletionReason as the job progresses. This is distinct from the already-open 'sagemaker DescribeTrainingJob returns AlgorithmSpecification.MetricDefinitions in the wrong order' (20261208T085207Z) — there the list is present but misordered; here the tuning job's list is absent — and from the open 'SageMaker job and image describes omit modeled members and documented defaults' (20261210T034307Z), which does not carry this fixture/step.
Traces: tuning-job-lists-its-training-jobs#task#6.

Cause 2 of 2 — CreatePresignedDomainUrl returns an AuthorizedUrl that is not an AWS-form Studio sign-in URL and that does not point at the endpoint the emulator serves on (fixture studio-domain-user-presigned-url-lifecycle, step task#8).
AWS: Smithy CreatePresignedDomainUrlResponse.AuthorizedUrl -> PresignedDomainUrl (string, no further constraint); AWS returns a Studio sign-in URL of the documented form https://<DomainId>.studio.<Region>.sagemaker.aws/auth?token=<opaque-session-token> (with the optional LandingUri appended as a redirect), i.e. a host derived from the domain id and region, the path /auth, and the session material carried in a query parameter named token. The concrete host, region and token value are per-environment and are NOT the requirement; the URL's structure and the fact that it addresses the endpoint the service actually serves are.
Emulator: the response is HTTP 200 but AuthorizedUrl is of a different shape — a loopback origin with a port that is not the data listener the replay reached the emulator on, a path of the form /_aws/sagemaker/user-profile/<domain-id>%2F<user-profile-name>/auth (domain and user profile percent-encoded into one path segment), and the session material in a query parameter named authToken rather than token. The replay graded the value against the recorded URL shape and reported value_mismatch for $.AuthorizedUrl.
Why: the URL is the entire product of this operation — a client (or a browser handed the URL) is supposed to be able to follow it to a Studio session. A client that parses the URL to extract the domain/region or the token query parameter finds neither, and a client that simply follows it is sent to an origin other than the one the emulator answers on, so the presigned-URL flow that works against AWS dead-ends against the emulator.
Hypothesis: the handler composes the URL from a separately bound console/UI origin rather than from the data endpoint the request arrived on, which is why the announced port differs from the listener that served the request.
Fix: the CreatePresignedDomainUrl handler in the sagemaker service crate (URL construction, not validation): mint the URL against the endpoint the emulator is reached on, use AWS's path and the token query-parameter name, and keep the domain id and user profile as addressable components rather than a single percent-encoded path segment.
Traces: studio-domain-user-presigned-url-lifecycle#task#8.

## Evidence
Cause 1 — fixture tuning-job-lists-its-training-jobs, step task#6, DescribeHyperParameterTuningJob, expected status 200, actual status 200.
Expected vs actual (from the replay divergence detail):
  $.ConsumedResources: missing (expected {'BillableTimeInSeconds': <shaped>, 'RuntimeInSeconds': <shaped>}, got None)
  $.HyperParameterTuningJobConfig.ParameterRanges.IntegerParameterRanges[0].ScalingType: missing (expected 'Auto', got None)
  $.TrainingJobDefinition.AlgorithmSpecification.MetricDefinitions: missing (expected a ~40-entry list of {Name, Regex} pairs such as {'Name': 'validation:logloss', 'Regex': '.*\\[[0-9]+\\].*#011validation-logloss:([-+]?[0-9]*\\.?[0-9]+(?:[eE][-+]?[0-9]+)?).*'}, got None)
  $.TrainingJobDefinition.EnableInterContainerTrafficEncryption: missing
  $.TrainingJobDefinition.EnableManagedSpotTraining: missing
  $.TrainingJobDefinition.EnableNetworkIsolation: missing
  $.TrainingJobDefinition.InputDataConfig[0].EnableFFM / InputDataConfig[1].EnableFFM: missing
  $.TrainingJobDefinition.OutputDataConfig.DisableModelUpload: missing
  $.TrainingJobDefinition.OutputDataConfig.RemoveJobNameFromS3OutputPath: missing
  $.TrainingJobDefinition.ResourceConfig.UseReservedCapacity: missing
  $.TrainingJobDefinition.StaticHyperParameters._tuning_objective_metric: missing
  $.TuningJobCompletionDetails: missing
  $.TuningJobCompletionReason: missing
Model citation: Smithy DescribeHyperParameterTuningJobResponse members TuningJobCompletionDetails (HyperParameterTuningJobCompletionDetails) and ConsumedResources (HyperParameterTuningJobConsumedResources.RuntimeInSeconds); HyperParameterAlgorithmSpecification.MetricDefinitions (MetricDefinitionList, @length 0..40); IntegerParameterRange.ScalingType (HyperParameterScalingType enum). ConsumedResources.BillableTimeInSeconds: recorded behavior only.

Cause 2 — fixture studio-domain-user-presigned-url-lifecycle, step task#8, CreatePresignedDomainUrl, expected status 200, actual status 200.
Expected vs actual (from the replay divergence detail): $.AuthorizedUrl: value_mismatch — expected a Studio sign-in URL of AWS's form (https://<DomainId>.studio.<Region>.sagemaker.aws/auth?token=<token>), got a URL of the form https://<loopback-host>:<port>/_aws/sagemaker/user-profile/<domain-id>%2F<user-profile-name>/auth?authToken=<token>. The announced port is not the data listener the replay reached the emulator on (the replay reported the emulator answering on its own data listener port). Host, port and token value are per-run and are not the requirement; the path form and the token query-parameter name are. Model citation: CreatePresignedDomainUrlResponse.AuthorizedUrl -> PresignedDomainUrl (string); URL form is documented behavior.

## Steps to Reproduce
Cause 1: replay fixture tuning-job-lists-its-training-jobs against the emulator and inspect step task#6. Equivalently: CreateHyperParameterTuningJob with a HyperParameterTuningJobConfig whose ParameterRanges.IntegerParameterRanges entry omits ScalingType and a TrainingJobDefinition whose AlgorithmSpecification carries MetricDefinitions, then call DescribeHyperParameterTuningJob with that HyperParameterTuningJobName. The 200 response omits ConsumedResources, TuningJobCompletionDetails, TuningJobCompletionReason, TrainingJobDefinition.AlgorithmSpecification.MetricDefinitions, IntegerParameterRanges[0].ScalingType ('Auto' on AWS), StaticHyperParameters._tuning_objective_metric and the training-definition boolean settings.

Cause 2: replay fixture studio-domain-user-presigned-url-lifecycle against the emulator and inspect step task#8. Equivalently: CreateDomain, CreateUserProfile, then CreatePresignedDomainUrl with that DomainId/UserProfileName. The 200 response's AuthorizedUrl is a /_aws/sagemaker/user-profile/<domain>%2F<user>/auth?authToken=... URL on an origin other than the endpoint the request was served on, instead of AWS's https://<DomainId>.studio.<Region>.sagemaker.aws/auth?token=... form.
