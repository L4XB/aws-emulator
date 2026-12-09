Issue-Source: trace-sweep-divergence
Issue-Trace: commitment-purchase-analysis-start-validation
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: commitment-purchase-analysis-start-validation cost-explorer-anomaly-feedback-validation cost-explorer-get-approximate-usage-records-refusals cost-explorer-savings-plans-purchase-recommendation-validation rightsizing-recommendation-request-validation cost-explorer-cost-category-definitions-list-validation cost-explorer-savings-plan-purchase-recommendation-details-unknown-id
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|StartCommitmentPurchaseAnalysis|4xx->4xx|$.message
Issue-Key: ce|ProvideAnomalyFeedback|4xx->4xx|$.message
Issue-Key: ce|GetApproximateUsageRecords|4xx->4xx|$.message
Issue-Key: ce|GetSavingsPlansPurchaseRecommendation|4xx->4xx|$.message
Issue-Key: ce|GetRightsizingRecommendation|4xx->4xx|$.message
Issue-Key: ce|ListCostCategoryDefinitions|4xx->4xx|$.message
Issue-Key: ce|GetSavingsPlanPurchaseRecommendationDetails|4xx->4xx|$.message
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# ce ValidationException messages render enum value sets and multi-constraint clauses in the wrong order

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartCommitmentPurchaseAnalysis

## Description
The ce service builds the human-readable part of its constraint-validation ValidationException in its own order rather than AWS's. Two orderings diverge: (a) the bracketed enum value set is emitted in the Smithy model's declaration order, where AWS emits a fixed per-enum order that is NOT the declaration order; (b) when one member violates two constraints, AWS emits the regular-expression clause before the length clause and the emulator emits length before pattern. Status (400) and error code (ValidationException) already match in every cause below; only the message text differs. This issue bundles 7 causes.

Cause 1 of 7: StartCommitmentPurchaseAnalysis, member commitmentPurchaseAnalysisConfiguration.savingsPlansPurchaseAnalysisConfiguration.analysisType.
AWS: recorded behavior only for the error shape (the CE Smithy model declares no ValidationException shape; Smithy: enum AnalysisType declares MAX_SAVINGS, CUSTOM_COMMITMENT, TARGET_AVERAGE_COVERAGE). 400, __type "ValidationException", message "1 validation error detected: Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum value set: [CUSTOM_COMMITMENT, TARGET_AVERAGE_COVERAGE, MAX_SAVINGS]". Fixed text: the "N validation error(s) detected: Value ... at ... failed to satisfy constraint: Member must satisfy enum value set: [...]" template; variable parts: the rejected value and the member path, both taken from the request. The bracketed set is a constant of the enum, not a request value.
Emulator: same status and code, but the set is rendered "[MAX_SAVINGS, CUSTOM_COMMITMENT, TARGET_AVERAGE_COVERAGE]" — the model's member order.
Why: a client or assertion that matches AWS's refusal text for an out-of-range enum sees a different body for the same bad input, so error-text matching and golden-response comparison break.
Fix: the shared constraint-validation message renderer used by the ce crate's generated validation layer — the enum-value-set clause must emit AWS's fixed order for each enum instead of iterating the model's members.
Traces: commitment-purchase-analysis-start-validation#task#3 (same cluster: task#4).

Cause 2 of 7: ProvideAnomalyFeedback, member feedback.
AWS: recorded behavior only (Smithy: enum AnomalyFeedbackType declares YES, NO, PLANNED_ACTIVITY). 400 ValidationException, value set rendered "[NO, YES, PLANNED_ACTIVITY]".
Emulator: value set rendered "[YES, NO, PLANNED_ACTIVITY]".
Why: same as cause 1.
Fix: same renderer.
Traces: cost-explorer-anomaly-feedback-validation#task#3.

Cause 3 of 7: GetApproximateUsageRecords, member approximationDimension.
AWS: recorded behavior only (Smithy: enum ApproximationDimension declares SERVICE, RESOURCE). 400 ValidationException, value set rendered "[RESOURCE, SERVICE]".
Emulator: value set rendered "[SERVICE, RESOURCE]".
Why: same as cause 1.
Fix: same renderer.
Traces: cost-explorer-get-approximate-usage-records-refusals#task#2.

Cause 4 of 7: GetSavingsPlansPurchaseRecommendation, member savingsPlansType.
AWS: recorded behavior only (Smithy: enum SupportedSavingsPlansType declares COMPUTE_SP, EC2_INSTANCE_SP, SAGEMAKER_SP, DATABASE_SP). 400 ValidationException, value set rendered "[DATABASE_SP, SAGEMAKER_SP, COMPUTE_SP, EC2_INSTANCE_SP]".
Emulator: value set rendered "[COMPUTE_SP, EC2_INSTANCE_SP, SAGEMAKER_SP, DATABASE_SP]".
Why: same as cause 1.
Fix: same renderer.
Traces: cost-explorer-savings-plans-purchase-recommendation-validation#task#1 (same cluster: task#2).

Cause 5 of 7: GetRightsizingRecommendation, member configuration.recommendationTarget.
AWS: recorded behavior only (Smithy: enum RecommendationTarget declares SAME_INSTANCE_FAMILY, CROSS_INSTANCE_FAMILY). 400 ValidationException, value set rendered "[CROSS_INSTANCE_FAMILY, SAME_INSTANCE_FAMILY]".
Emulator: value set rendered "[SAME_INSTANCE_FAMILY, CROSS_INSTANCE_FAMILY]".
Why: same as cause 1.
Fix: same renderer.
Traces: rightsizing-recommendation-request-validation#task#1.

Cause 6 of 7: ListCostCategoryDefinitions, member effectiveOn, when one value violates both the pattern and the minimum length.
AWS: recorded behavior only (Smithy: ZonedDateTime @length(min 20, max 25) and @pattern "^\\d{4}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d(([+-]\\d\\d:\\d\\d)|Z)$"). 400 ValidationException, message "2 validation errors detected: " followed by the regular-expression clause FIRST and the "Member must have length greater than or equal to 20" clause SECOND, the two joined by "; ". Fixed text: the preamble, the clause templates and the pattern literal; variable parts: the rejected value and the member path.
Emulator: emits the same two clauses with length first and pattern second.
Why: a client diffing or parsing the ordered clause list of a multi-constraint refusal gets a different message for the same input.
Fix: same renderer — clause emission order for one member must be pattern before length, matching AWS.
Traces: cost-explorer-cost-category-definitions-list-validation#task#3.

Cause 7 of 7: GetSavingsPlanPurchaseRecommendationDetails, member recommendationDetailId, same double violation.
AWS: recorded behavior only (Smithy: RecommendationDetailId-style member @length(36,36) and @pattern "^[\\S\\s]{8}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{12}$"). 400 ValidationException, "2 validation errors detected: " with the regular-expression clause first and "Member must have length greater than or equal to 36" second.
Emulator: length clause first, pattern clause second.
Why: same as cause 6.
Fix: same renderer.
Traces: cost-explorer-savings-plan-purchase-recommendation-details-unknown-id#task#2.

## Evidence
Cause 1 — expected $.message "...Member must satisfy enum value set: [CUSTOM_COMMITMENT, TARGET_AVERAGE_COVERAGE, MAX_SAVINGS]", actual "...[MAX_SAVINGS, CUSTOM_COMMITMENT, TARGET_AVERAGE_COVERAGE]" (status 400 both).
Cause 2 — expected "[NO, YES, PLANNED_ACTIVITY]", actual "[YES, NO, PLANNED_ACTIVITY]".
Cause 3 — expected "[RESOURCE, SERVICE]", actual "[SERVICE, RESOURCE]".
Cause 4 — expected "[DATABASE_SP, SAGEMAKER_SP, COMPUTE_SP, EC2_INSTANCE_SP]", actual "[COMPUTE_SP, EC2_INSTANCE_SP, SAGEMAKER_SP, DATABASE_SP]".
Cause 5 — expected "[CROSS_INSTANCE_FAMILY, SAME_INSTANCE_FAMILY]", actual "[SAME_INSTANCE_FAMILY, CROSS_INSTANCE_FAMILY]".
Cause 6 — expected "2 validation errors detected: Value '2026-01-01' at 'effectiveOn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^\\d{4}-\\d\\d-\\d\\dT\\d\\d:\\d\\d:\\d\\d(([+-]\\d\\d:\\d\\d)|Z)$; Value '2026-01-01' at 'effectiveOn' failed to satisfy constraint: Member must have length greater than or equal to 20", actual the same two clauses with length first.
Cause 7 — expected the regular-expression clause before "Member must have length greater than or equal to 36" for 'recommendationDetailId', actual the reverse.
(The quoted values above are the recorded runs' inputs; the requirement is the ordering and the fixed template, not those particular values.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture commitment-purchase-analysis-start-validation step task#3 (POST / with X-Amz-Target AWSInsightsIndexService.StartCommitmentPurchaseAnalysis and savingsPlansPurchaseAnalysisConfiguration.analysisType = "NOT_AN_ANALYSIS_TYPE").
3. Compare $.message against the recorded response: the bracketed enum value set comes back in the model's declaration order instead of AWS's.
4. Repeat for each fixture#step listed in trace_ids; causes 6 and 7 instead show the two constraint clauses for one member in the reverse order.
