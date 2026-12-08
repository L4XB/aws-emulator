Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-training-job-hyperparameter-numeric-precision-preserved
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-training-job-hyperparameter-numeric-precision-preserved
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker|DescribeTrainingJob|2xx->2xx|$.AlgorithmSpecification.MetricDefinitions[*]
Issue-Commit: 8bc6fcf398f8d850f4cda4da7cfc8d6ce8ac5e87

# sagemaker DescribeTrainingJob returns AlgorithmSpecification.MetricDefinitions in the wrong order

> _Note: this issue was identified against the code base at commit `8bc6fcf398f8d850f4cda4da7cfc8d6ce8ac5e87`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeTrainingJob

## Description
Cause 1 of 1: DescribeTrainingJob's AlgorithmSpecification.MetricDefinitions list is not returned in the order AWS returns it, so element-by-element comparison of the list fails at 20 of its positions.

AWS: Smithy (services/service-com-amazonaws-sagemaker-sagemaker): AlgorithmSpecification.MetricDefinitions targets MetricDefinitionList, a `list` (NOT a set — no @uniqueItems) of MetricDefinition with @length min 0 / max 40; MetricDefinition.Name (MetricName, @required, @length 1..255, @pattern ^.+$) and MetricDefinition.Regex (MetricRegex, @required, @length 1..500, @pattern ^.+$). Because the member is a modeled list, its ordering is part of the response value: AWS echoes a training job's metric definitions in a stable, defined sequence — the sequence the algorithm/the CreateTrainingJob request established — and DescribeTrainingJob replays that same sequence on every describe. The recorded response (status 200) carries the metric-definition catalog for the job's built-in algorithm in a specific order, e.g. index 22 = {Name: "test:macro_f_beta", Regex: "#quality_metric: host=\\S+, test macro_f_\\S+ <score>=(\\S+)"}, index 23 = {Name: "test:objective_loss", ...}, index 24 = {Name: "validation:binary_balanced_accuracy", ...}, index 27 = {Name: "train:binary_classification_accuracy", ...}.

Emulator: also answers 200, but the elements at list positions 2, 3, 4, 5, 6, 8, 9, 22, 23, 24, 26, 27, 28, 29, 30, 33, 34, 35, 37 and 38 are different MetricDefinition entries than the ones AWS has at those positions. The names it serves are drawn from the same metric catalog but sequenced differently — at index 22 it serves {Name: "validation:precision", Regex: "#quality_metric: host=\\S+, validation precision <score>=(\\S+)"} where AWS has "test:macro_f_beta", at 23 "validation:recall" where AWS has "test:objective_loss", at 24 "test:absolute_loss" where AWS has "validation:binary_balanced_accuracy", at 26 "test:binary_log_loss" where AWS has "validation:multiclass_top_k_accuracy", at 27 "test:dcg" where AWS has "train:binary_classification_accuracy", at 29 "test:macro_precision" where AWS has "test:multiclass_top_k_accuracy". Half the list's positions therefore hold the wrong element, and any entry that falls off the modeled 40-item @length ceiling after the reshuffle is dropped from the response entirely. The permutation is consistent with the catalog being held in an unordered or name-sorted container (a set/HashMap/BTreeMap keyed by metric name) rather than in the ordered list AWS defines.

Why: a client that consumes MetricDefinitions positionally gets the wrong metric. Hyperparameter-tuning and metric-scraping clients pair the Nth definition with the Nth configured objective/metric, render the list in the order the console and the SDK show it, or diff a describe against the definitions they submitted to confirm the job was registered as asked; with the order permuted each of those reads a regex against the wrong metric name, so a tuning objective resolves to a different metric and a submitted-vs-stored comparison reports a spurious change. An entry pushed out of the list is worse: the metric is never published to CloudWatch for that job as far as the client can tell.

Fix: the sagemaker DescribeTrainingJob response serializer / the training-job state that holds AlgorithmSpecification.MetricDefinitions. The catalog must be stored and emitted as an order-preserving sequence (Vec, in the order CreateTrainingJob supplied it, or the algorithm's fixed default order for a built-in algorithm) instead of an unordered/sorted-by-name container, and the whole list must be echoed without truncation.

Traces: sagemaker-training-job-hyperparameter-numeric-precision-preserved#task#4 (DescribeTrainingJob, expected 200 / actual 200, 20 element mismatches under $.AlgorithmSpecification.MetricDefinitions).

## Evidence
Fixture sagemaker-training-job-hyperparameter-numeric-precision-preserved, step task#4, operation DescribeTrainingJob, service sagemaker. verdict=mismatch, expected_status=200, actual_status=200 (the status and envelope are right; only the list contents diverge).

Diverging keys reported by the replay: $.AlgorithmSpecification.MetricDefinitions[2], [3], [4], [5], [6], [8], [9], [22], [23], [24], [26], [27], [28], [29], [30], [33], [34], [35], [37], [38] — 20 of the list's positions.

Expected vs actual at the reported positions:
- [22] expected {"Name": "test:macro_f_beta", "Regex": "#quality_metric: host=\\S+, test macro_f_\\S+ <score>=(\\S+)"}; got {"Name": "validation:precision", "Regex": "#quality_metric: host=\\S+, validation precision <score>=(\\S+)"}
- [23] expected {"Name": "test:objective_loss", "Regex": "#quality_metric: host=\\S+, test \\S+_objective <loss>=(\\S+)"}; got {"Name": "validation:recall", "Regex": "#quality_metric: host=\\S+, validation recall <score>=(\\S+)"}
- [24] expected {"Name": "validation:binary_balanced_accuracy", "Regex": "#quality_metric: host=\\S+, validation balanced_accuracy <score>=(\\S+)"}; got {"Name": "test:absolute_loss", "Regex": "#quality_metric: host=\\S+, test absolute_loss <loss>=(\\S+)"}
- [26] expected {"Name": "validation:multiclass_top_k_accuracy", ...}; got {"Name": "test:binary_log_loss", "Regex": "#quality_metric: host=\\S+, test binary_logloss <None>=(\\S+)"}
- [27] expected {"Name": "train:binary_classification_accuracy", ...}; got {"Name": "test:dcg", "Regex": "#quality_metric: host=\\S+, test dcg <score>=(\\S+)"}
- [29] expected {"Name": "test:multiclass_top_k_accuracy", ...}; got {"Name": "test:macro_precision", ...}
- [30] expected {"Name": "validation:binary_classification_accuracy", ...}
(The names, regexes and index numbers above are this recording's instance of the fault; the requirement is the general one — the list is ordered and must be echoed in AWS's order, complete, for whatever metric definitions the job carries.)

Model basis: MetricDefinitionList = list of MetricDefinition, @length min 0 max 40, no @uniqueItems; MetricDefinition.Name/@required, .Regex/@required. A modeled list is position-significant, so a permutation of it is a wire divergence even though every byte of the envelope and the status match.

No open issue covers this: the open sagemaker issues concern job execution (training/processing jobs never run), stubs, lineage ARNs, runtime/featurestore/metrics crates and CloudFormation resource types — none names DescribeTrainingJob's MetricDefinitions ordering, and none carries this fixture#step.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Replay fixture `sagemaker-training-job-hyperparameter-numeric-precision-preserved` and stop at step `task#4` (DescribeTrainingJob for the training job created earlier in the fixture).
3. Compare the response's $.AlgorithmSpecification.MetricDefinitions array against the recorded one element by element (not as an unordered set).
4. Observe HTTP 200 from both, but 20 positions (2,3,4,5,6,8,9,22,23,24,26,27,28,29,30,33,34,35,37,38) hold a different MetricDefinition than AWS has there — e.g. position 22 holds "validation:precision" where AWS has "test:macro_f_beta".
5. Expected: the array matches AWS's order exactly and contains every definition; actual: the same catalog permuted, with entries beyond the 40-item ceiling lost.
