Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-training-job-hyperparameter-numeric-precision-preserved
Issue-Step: task#4
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-training-job-hyperparameter-numeric-precision-preserved
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.AlgorithmSpecification.MetricDefinitions[*].Regex
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 63113602e205db05153c7e3490cab655ef981980

# SageMaker built-in linear-learner multiclass log-loss metric regex names the wrong logged token

> _Note: this issue was identified against the code base at commit `63113602e205db05153c7e3490cab655ef981980`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTrainingJob

## Description
Cause 1 of 1: the metric set SageMaker reports for a training job launched from the built-in linear-models image carries one entry whose Regex names a log token the container does not write.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker/smithy-model/com-amazonaws-sagemaker-sagemaker.json) models AlgorithmSpecification$MetricDefinitions as a MetricDefinitionList of MetricDefinition{Name, Regex} — "Each object specifies the metric name and regular expressions used to parse algorithm logs" — and says nothing about the values a built-in algorithm's set holds, so for the entry's content this is recorded behavior only. The recording of DescribeTrainingJob for a job on that built-in image shows AWS reporting the entry whose Name is the validation-channel multiclass log loss with Regex '#quality_metric: host=\\S+, validation multi_logloss <None>=(\\S+)' — i.e. the container logs that measurement under the token 'multi_logloss'. The surrounding template is fixed ('#quality_metric: host=\\S+, ' + channel + ' ' + logged token + ' <' + value kind + '>=(\\S+)'); only the channel, the token and the value kind vary per entry, and none of them come from the request.
Emulator: the same 200 response and the same entry position and Name, but the Regex reads '#quality_metric: host=\\S+, validation multiclass_logloss <None>=(\\S+)' — the token spelled 'multiclass_logloss'. The crate states outright that this one token was inferred rather than recorded ("one entry's EXPRESSION stands on it: validation:multiclass_log_loss's logged token, written the way the binary classifier's log loss is written, because no source available here states the token that container writes a multiclass log loss under"), and the recording now states it: it is 'multi_logloss'.
Why: the Regex is what a caller uses to read the metric out of the job's logs — SageMaker publishes the metric to CloudWatch by applying it, and tooling that re-applies the reported expression does the same. An expression naming a token no line contains matches nothing, so the multiclass log loss is silently never collected: no error, just a metric that is always absent, and any tuning or reporting keyed on it sees no value.
Fix: the built-in linear-models metric table in this service's state — the logged-token constant for the multiclass log loss, which the table's validation-channel multiclass_log_loss entry is built from. Only that one token changes; the entry's Name, its position in the sequence and every other entry are already correct.
Traces: sagemaker-training-job-hyperparameter-numeric-precision-preserved#task#4.

## Evidence
Fixture sagemaker-training-job-hyperparameter-numeric-precision-preserved, step task#4, DescribeTrainingJob of a job launched from the built-in linear-models image (HTTP 200 both sides; the only diverging key is one entry's Regex):
  Expected (recorded AWS): $.AlgorithmSpecification.MetricDefinitions[33].Regex = '#quality_metric: host=\\S+, validation multi_logloss <None>=(\\S+)'
  Actual (emulator):       $.AlgorithmSpecification.MetricDefinitions[33].Regex = '#quality_metric: host=\\S+, validation multiclass_logloss <None>=(\\S+)'
  Replay cluster: service=sagemaker|DescribeTrainingJob|status=200->200|keys=$.AlgorithmSpecification.MetricDefinitions[33].Regex — "value_mismatch".

In the checkout:
  services/service-com-amazonaws-sagemaker-sagemaker/src/state/builtin_algorithm_metrics.rs:184  MULTICLASS_LOG_LOSS_TOKEN = "multiclass_logloss"  (the diverging value)
  .../builtin_algorithm_metrics.rs:373-378  the LINEAR_MODELS_PUBLISHED entry quality(VALIDATION, "multiclass_log_loss", MULTICLASS_LOG_LOSS_TOKEN, NO_VALUE_KIND) — the entry reported at index 33
  .../builtin_algorithm_metrics.rs:437  linear_models_quality_regex(): format!("#quality_metric: host=\\S+, {channel} {token} <{kind}>=(\\S+)") — the fixed template the token is interpolated into
  .../builtin_algorithm_metrics.rs:321-328  the crate's own note that this token was inferred by symmetry with BINARY_LOG_LOSS_TOKEN rather than recorded

No open issue covers this entry: 20261219T204210Z-sagemaker-describetrainingjob-and-describeendpoint-project-wrong-secondary-status.md concerns secondary-status messages and an ECR host, and 20261214T074842Z-sagemaker-describes-publish-a-category-independent-job-config.md concerns a TUNING job's metric definitions being dropped, not a wrong token in the training job's built-in set.

## Steps to Reproduce
1. Boot the emulator and point a botocore sagemaker client at it.
2. Create a training job whose AlgorithmSpecification names the built-in linear-models image (TrainingImage = the linear-learner repository path) and states NO MetricDefinitions of its own, so the service reports the algorithm's published set.
3. sagemaker.describe_training_job(TrainingJobName=<that job>).
4. In the response, find AlgorithmSpecification.MetricDefinitions, the entry whose Name is the validation-channel multiclass log loss (reported at index 33 of the sequence).
5. Observe Regex '#quality_metric: host=\\S+, validation multiclass_logloss <None>=(\\S+)'. AWS reports '#quality_metric: host=\\S+, validation multi_logloss <None>=(\\S+)'.
6. Re-replay sagemaker-training-job-hyperparameter-numeric-precision-preserved (step task#4) to confirm a fix.
