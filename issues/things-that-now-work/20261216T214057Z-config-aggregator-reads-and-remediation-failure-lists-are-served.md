Issue-Source: trace-sweep-divergence
Issue-Trace: config-aggregators-describe-name-count-edge
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: config-aggregators-describe-name-count-edge config-aggregate-rule-details-compliance-type-values config-start-remediation-execution-resource-key-bounds
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config|DescribeConfigurationAggregators|4xx->4xx|$.__type
Issue-Key: config|DescribeConfigurationAggregators|4xx->4xx|$.message
Issue-Key: config|DescribeConfigurationAggregators|2xx->4xx|$.ConfigurationAggregators
Issue-Key: config|DescribeConfigurationAggregators|2xx->4xx|status
Issue-Key: config|DescribeConfigurationAggregators|2xx->2xx|$.ConfigurationAggregators[*].ConfigurationAggregatorArn
Issue-Key: config|GetAggregateComplianceDetailsByConfigRule|2xx->4xx|$.AggregateEvaluationResults
Issue-Key: config|GetAggregateComplianceDetailsByConfigRule|2xx->4xx|status
Issue-Key: config|StartRemediationExecution|2xx->2xx|$.FailedItems[*]
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# Aggregator reads and remediation failure lists are served from wrong state

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConfigurationAggregators

## Description
This issue bundles 5 net-new causes in which AWS Config reads answer from the emulator's own state rather than from the state the recorded API established: an aggregator listing refuses requests AWS serves, serves an ARN that does not match the one creation returned, an aggregate-compliance read refuses where AWS returns an empty result, and a remediation start over-reports failed items.

Cause 1 of 5: DescribeConfigurationAggregators naming more aggregators than the modeled list bound, none of which exist.
AWS: resolves the names against state first and returns HTTP 400 __type NoSuchConfigurationAggregatorException with message "At least one of the configuration aggregators does not exist. Check the configuration aggregator names and try again." — entirely fixed text, naming no aggregator. Smithy: DescribeConfigurationAggregators.ConfigurationAggregatorNames targets ConfigurationAggregatorNameList (@length 0..10) and the operation models NoSuchConfigurationAggregatorException (httpError 400); the recording shows the existence check taking precedence over the list bound.
Emulator: HTTP 400 __type ValidationException with "1 validation error detected: Value '[<name>, <name>, ...]' at 'configurationAggregatorNames' failed to satisfy constraint: Member must have length less than or equal to 10".
Why: a client gets a malformed-request verdict instead of the authoritative "one of these does not exist", so create-on-missing and reconciliation paths keyed on NoSuchConfigurationAggregatorException never run.
Fix: DescribeConfigurationAggregators handler — resolve the named aggregators before applying the list-length constraint.
Traces: fixture config-aggregators-describe-name-count-edge, step task#2.

Cause 2 of 5: DescribeConfigurationAggregators naming an aggregator that DOES exist.
AWS: HTTP 200 with ConfigurationAggregators carrying one entry for the aggregator — AccountAggregationSources (AccountIds, AllAwsRegions, AwsRegions as configured at creation), ConfigurationAggregatorArn, ConfigurationAggregatorName equal to the requested name, CreationTime and LastUpdatedTime. Smithy: the operation returns ConfigurationAggregatorList and models no error for a resolvable name.
Emulator: HTTP 400 — the ConfigurationAggregators member is absent entirely, so an existing aggregator cannot be read back by name.
Why: the primary read path of the aggregator API is unusable: a client that creates an aggregator and then describes it by name is refused, so no aggregator-backed workflow can proceed.
Fix: DescribeConfigurationAggregators handler/state lookup — serve stored aggregators for a by-name request.
Traces: fixture config-aggregators-describe-name-count-edge, step task#3.

Cause 3 of 5: DescribeConfigurationAggregators does not echo the ARN that creation returned.
AWS: the ConfigurationAggregatorArn served by a describe is byte-identical to the ARN returned when the aggregator was created — the fixture captures the created ARN and asserts the describe against it. The requirement is identity between the create response and every later read, not any particular literal ARN (account, region and the generated id differ per environment).
Emulator: serves an ARN whose final path segment is a freshly generated config-aggregator-<token> that does not correspond to the ARN creation returned, so the assertion against the captured value fails.
Why: a client that stores the ARN from CreateConfigurationAggregator and later matches it against a describe (for tagging, IAM policy or drift checks) finds no match, and ARN-keyed bookkeeping breaks.
Fix: the aggregator state — persist the ARN minted at creation and serve that same value from DescribeConfigurationAggregators rather than re-minting one per read.
Traces: fixture config-aggregators-describe-name-count-edge, step task#4.

Cause 4 of 5: GetAggregateComplianceDetailsByConfigRule for an aggregator/rule/account/region with no aggregated results.
AWS: HTTP 200 with AggregateEvaluationResults present and EMPTY — an absence of aggregated evaluations is an empty list, not a refusal. Smithy: the operation returns AggregateEvaluationResults (AggregateEvaluationResultList) and models NoSuchConfigurationAggregatorException and ValidationException (both httpError 400) for genuinely bad input only; ConfigRuleName is @length 1..128 @pattern "\\S", AccountId @pattern "^\\d{12}$", AwsRegion @length 1..64, ComplianceType an enum.
Emulator: HTTP 400 with AggregateEvaluationResults absent.
Why: a client paging aggregate compliance details treats an empty page as "nothing yet" and continues; a 400 is treated as a client error and aborts the sweep.
Fix: GetAggregateComplianceDetailsByConfigRule handler — return an empty AggregateEvaluationResults for a resolvable aggregator with no matching evaluations.
Traces: fixture config-aggregate-rule-details-compliance-type-values, step task#7 (cluster also covers task#8).

Cause 5 of 5: StartRemediationExecution reports an extra entry in FailedItems.
AWS: FailedItems lists ONLY the resource keys whose remediation could not be started; a key the service accepts is omitted from the list. Smithy: StartRemediationExecution output FailedItems targets ResourceKeys (@length 1..100), and the operation models NoSuchRemediationConfigurationException / InvalidParameterValueException for whole-request refusals (httpError 400).
Emulator: HTTP 200, but FailedItems carries an additional entry (a resourceType/resourceId pair from the request) that the recording shows absent — the emulator classifies a key as failed that AWS does not.
Why: a client that retries or alerts on FailedItems acts on resources whose remediation actually started, producing spurious retries and false remediation-failure signals.
Fix: the StartRemediationExecution handler's per-key failure classification.
Traces: fixture config-start-remediation-execution-resource-key-bounds, step task#5.

Note: the open issue 20261216T061934Z-config-2-net-new-causes-conformance-pack-deployment.md owns the conformance-pack deployment state and StartResourceEvaluation id-shape divergences; none of the 5 causes above are covered by it.

## Evidence
Replay of trace set simparity-wire-aws-v1 (171 fixtures, 774 steps, 64 mismatched).

Cause 1 — config-aggregators-describe-name-count-edge#task#2, DescribeConfigurationAggregators, expected 400 / actual 400:
  $.__type: expected 'NoSuchConfigurationAggregatorException', got 'ValidationException'
  $.message: expected 'At least one of the configuration aggregators does not exist. Check the configuration aggregator names and try again.', got "1 validation error detected: Value '[<11 aggregator names>]' at 'configurationAggregatorNames' failed to satisfy constraint: Member must have length less than or equal to 10"

Cause 2 — config-aggregators-describe-name-count-edge#task#3:
  status: expected 200, got 400
  $.ConfigurationAggregators: missing (expected [{'AccountAggregationSources': [{'AccountIds': ['<12-digit account>'], 'AllAwsRegions': False, 'AwsRegions': ['<region>']}], 'ConfigurationAggregatorArn': '<shaped-not-asserted>', 'ConfigurationAggregatorName': '<created aggregator name>', 'CreationTime': '<shaped-not-asserted>', 'LastUpdatedTime': '<shaped-not-asserted>'}], got None)

Cause 3 — config-aggregators-describe-name-count-edge#task#4, expected 200 / actual 200:
  $.ConfigurationAggregators[0].ConfigurationAggregatorArn: expected the ARN captured from the create step, got an ARN ending in a newly generated 'config-aggregator-<token>' segment

Cause 4 — config-aggregate-rule-details-compliance-type-values#task#7 (cluster also covers task#8), GetAggregateComplianceDetailsByConfigRule:
  status: expected 200, got 400
  $.AggregateEvaluationResults: missing (expected [], got None)

Cause 5 — config-start-remediation-execution-resource-key-bounds#task#5, StartRemediationExecution, expected 200 / actual 200:
  $.FailedItems[1]: extra (expected None, got {'resourceType': '<type>', 'resourceId': '<id>'})

Model evidence: ConfigurationAggregatorNameList @length 0..10 and DescribeConfigurationAggregators errors include NoSuchConfigurationAggregatorException (400); GetAggregateComplianceDetailsByConfigRule returns AggregateEvaluationResults and models NoSuchConfigurationAggregatorException/ValidationException (400); StartRemediationExecution output FailedItems targets ResourceKeys (@length 1..100).

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the simparity-wire-aws-v1 wire corpus.
3. Cause 1: config-aggregators-describe-name-count-edge#task#2 — DescribeConfigurationAggregators with more than 10 non-existent aggregator names; expect NoSuchConfigurationAggregatorException.
4. Cause 2: same fixture task#3 — DescribeConfigurationAggregators naming an aggregator created earlier in the fixture; expect 200 with one ConfigurationAggregators entry.
5. Cause 3: same fixture task#4 — compare ConfigurationAggregators[0].ConfigurationAggregatorArn against the ARN the create step returned; they must be identical.
6. Cause 4: config-aggregate-rule-details-compliance-type-values#task#7 — GetAggregateComplianceDetailsByConfigRule with a valid aggregator, rule, AccountId, AwsRegion and ComplianceType that match nothing; expect 200 with AggregateEvaluationResults: [].
7. Cause 5: config-start-remediation-execution-resource-key-bounds#task#5 — StartRemediationExecution with the fixture's resource keys and compare FailedItems; the emulator adds an entry the recording does not have.
