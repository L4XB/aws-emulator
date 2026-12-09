Issue-Source: trace-sweep-divergence
Issue-Trace: list-data-quality-results-v2-filter-and-token-rejections
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: list-data-quality-results-v2-filter-and-token-rejections list-data-quality-rule-recommendation-runs-filter-and-token-rejections glue-data-quality-batch-result-id-bounds glue-data-quality-ruleset-evaluation-run-cancel-and-recancel glue-data-quality-ruleset-evaluation-run-scores-own-table
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|ListDataQualityResultsV2|4xx->2xx|$.Message
Issue-Key: glue|ListDataQualityResultsV2|4xx->2xx|$.__type
Issue-Key: glue|ListDataQualityResultsV2|4xx->2xx|status
Issue-Key: glue|ListDataQualityResultsV2|4xx->4xx|$.Message
Issue-Key: glue|ListDataQualityRuleRecommendationRuns|4xx->4xx|$.Message
Issue-Key: glue|ListDataQualityRuleRecommendationRuns|4xx->2xx|$.Message
Issue-Key: glue|ListDataQualityRuleRecommendationRuns|4xx->2xx|$.__type
Issue-Key: glue|ListDataQualityRuleRecommendationRuns|4xx->2xx|status
Issue-Key: glue|BatchGetDataQualityResult|4xx->2xx|$.__type
Issue-Key: glue|BatchGetDataQualityResult|4xx->2xx|status
Issue-Key: glue|CancelDataQualityRulesetEvaluationRun|2xx->2xx|$
Issue-Key: glue|GetDataQualityRulesetEvaluationRun|2xx->2xx|$.AdditionalDataSources
Issue-Key: glue|GetDataQualityRulesetEvaluationRun|2xx->2xx|$.AdditionalRunOptions
Issue-Key: glue|GetDataQualityResult|2xx->2xx|$.EvaluationRunMode
Issue-Key: glue|GetDataQualityResult|2xx->2xx|$.RuleResults[*].EvaluatedMetrics
Issue-Key: glue|GetDataQualityResult|2xx->2xx|$.RuleResults[*].EvaluationMessage
Issue-Commit: 883cea5e8fbb1385127212fc92704fef00005093

# Glue data-quality list and run APIs skip filter refusals and omit run fields

> _Note: this issue was identified against the code base at commit `883cea5e8fbb1385127212fc92704fef00005093`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDataQualityResultsV2

## Description
Eight causes in the Glue data-quality surface: the list operations do not validate their filter criteria or pagination tokens, and the run/result reads drop modelled output members (including an entirely empty cancel response).

AWS (general): the data-quality list operations validate FilterCriteria and NextToken before reading, refusing with 400 InvalidInputException (Smithy: com.amazonaws.glue#InvalidInputException, client, httpError 400, member `Message`; bound to ListDataQualityResultsV2, ListDataQualityRuleRecommendationRuns, BatchGetDataQualityResult). The run/result reads return every member the model declares.

Emulator (general): the filter/token checks are missing (200 returned), and the reads serialize only the members the emulator happens to store.

Why: a client that relies on a refusal to detect a bad filter or a stale/forged pagination token silently receives a wrong, apparently-successful page; and a client reading a cancelled or completed run cannot see the run mode, the run options or the per-rule evaluation detail, so dashboards and conditional logic over those fields are blank.

Fix: the data-quality list handlers' input validation (filter-window and token checks) and the data-quality run/result serializers and state.

Cause 1 of 8: ListDataQualityResultsV2 with PublishedAfter later than PublishedBefore. AWS: 400 InvalidInputException, Message "PublishedAfter <after> must be before PublishedBefore <before>" — fixed text "must be before" with the two submitted timestamps rendered as the request supplies them. Emulator: 200. Trace: list-data-quality-results-v2-filter-and-token-rejections#task#4.
Cause 2 of 8: ListDataQualityResultsV2 with a DataSource carrying a member other than GlueTable. AWS: 400 with Message "DataSource must contain only GlueTable" (fixed text); emulator answers 400 with its own "Invalid DataSource: Must contain either GlueTable or DataQualityGlueTable". Trace: list-data-quality-results-v2-filter-and-token-rejections#task#5.
Cause 3 of 8: ListDataQualityRuleRecommendationRuns with FilterCriteria set but no Glue table. AWS: 400 with Message "Glue table must be set if Filter Criteria is set" (fixed text); emulator answers its own "Invalid DataSource: Must contain either GlueTable or DataQualityGlueTable". Trace: list-data-quality-rule-recommendation-runs-filter-and-token-rejections#task#4.
Cause 4 of 8: ListDataQualityRuleRecommendationRuns with an unparseable NextToken. AWS: 400 InvalidInputException, Message "Invalid pagination token" (fixed text). Emulator: 200. Trace: list-data-quality-rule-recommendation-runs-filter-and-token-rejections#task#6.
Cause 5 of 8: BatchGetDataQualityResult with the input this step sends is refused by AWS with 400 InvalidInputException; the emulator answers 200. Trace: glue-data-quality-batch-result-id-bounds#task#4.
Cause 6 of 8: CancelDataQualityRulesetEvaluationRun returns an EMPTY body. AWS returns the run's RunId plus its Status. Trace: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#10.
Cause 7 of 8: GetDataQualityRulesetEvaluationRun omits AdditionalDataSources (AWS returns an empty map, not an absent member) and AdditionalRunOptions (AWS returns the run's Engine/ObservationMode/ObservationScope). Trace: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#11.
Cause 8 of 8: GetDataQualityResult omits EvaluationRunMode (Smithy: GetDataQualityResultV2.EvaluationRunMode targets the DataQualityEvaluationRunMode enum; the same member exists on GetDataQualityResult) and omits per-rule EvaluatedMetrics and EvaluationMessage on a failing rule result — AWS reports the metric map it evaluated and the message "Value: <metric value> does not meet the constraint requirement!" (fixed text with the evaluated value). Trace: glue-data-quality-ruleset-evaluation-run-scores-own-table#task#11.

## Evidence
Cause 1: status expected 400, got 200; $.__type and $.Message missing (expected 'PublishedAfter ... must be before PublishedBefore ...').
Cause 2: $.Message expected 'DataSource must contain only GlueTable', got 'Invalid DataSource: Must contain either GlueTable or DataQualityGlueTable'.
Cause 3: $.Message expected 'Glue table must be set if Filter Criteria is set', got 'Invalid DataSource: Must contain either GlueTable or DataQualityGlueTable'.
Cause 4: status expected 400, got 200; $.Message missing (expected 'Invalid pagination token').
Cause 5: status expected 400, got 200; $.__type missing (expected 'InvalidInputException').
Cause 6: $ empty_body — expected {RunId, Status}, got {}.
Cause 7: $.AdditionalDataSources missing (expected {}); $.AdditionalRunOptions missing (expected {Engine, ObservationMode, ObservationScope}).
Cause 8: $.EvaluationRunMode missing (expected 'ON_DEMAND'); $.RuleResults[1].EvaluatedMetrics missing (expected the Column.n.Minimum metric map); $.RuleResults[1].EvaluationMessage missing (expected 'Value: 1.0 does not meet the constraint requirement!').

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 and inspect list-data-quality-results-v2-filter-and-token-rejections#task#4 and #task#5; list-data-quality-rule-recommendation-runs-filter-and-token-rejections#task#4 and #task#6; glue-data-quality-batch-result-id-bounds#task#4; glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#10 and #task#11; glue-data-quality-ruleset-evaluation-run-scores-own-table#task#11.
