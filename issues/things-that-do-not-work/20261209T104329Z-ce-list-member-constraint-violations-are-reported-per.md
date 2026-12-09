Issue-Source: trace-sweep-divergence
Issue-Trace: cost-explorer-list-commitment-purchase-analyses-refusals
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-explorer-list-commitment-purchase-analyses-refusals cost-explorer-savings-plans-recommendation-generation-list-validation cost-allocation-tag-list-filter-validation
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|ListCommitmentPurchaseAnalyses|4xx->4xx|$.message
Issue-Key: ce|ListSavingsPlansPurchaseRecommendationGeneration|4xx->4xx|$.message
Issue-Key: ce|ListCostAllocationTags|4xx->4xx|$.message
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# ce list-member constraint violations are reported per element instead of AWS's whole-list clause

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListCommitmentPurchaseAnalyses

## Description
When a list member violates a constraint, AWS reports ONE validation error against the list member itself, renders the offending value in its list form, and aggregates the element's constraints into a single bracketed "Member must satisfy constraint: [...]" clause. The emulator instead emits one error per element, paths the error at '<list>.<index>.member', and renders the element value bare — so the preamble count, the member path, the value rendering and the clause structure all differ. Status 400 and code ValidationException already match. This issue bundles 3 causes.

Cause 1 of 3: ListCommitmentPurchaseAnalyses, member analysisIds.
AWS: recorded behavior only for the error shape (ValidationException is not modeled in the CE model; Smithy: AnalysisIds is a list @length(0, 600) whose member AnalysisId has @length(36, 36) and @pattern "^[\\S\\s]{8}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{12}$"). 400, __type "ValidationException", message "1 validation error detected: Value '[<element>]' at 'analysisIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 36, Member must have length greater than or equal to 36, Member must satisfy regular expression pattern: ^[\\S\\s]{8}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{12}$]". Fixed text: the preamble, the "Member must satisfy constraint: [...]" wrapper, the three inner clauses in that order and the pattern literal; variable parts: the list's elements (rendered inside square brackets) and the list member's name, both from the request.
Emulator: 400 ValidationException with message "2 validation errors detected: " and two separate clauses, each at path 'analysisIds.1.member' and each naming the bare element value — the length-max clause is missing and the aggregate wrapper is absent.
Why: a client that parses the refusal to find which request member was rejected reads 'analysisIds.1.member', a path AWS never emits, and sees a different error count; text assertions against AWS's refusal fail.
Fix: the ce crate's request-validation layer — collection members must produce one aggregated error for the list member instead of per-element errors.
Traces: cost-explorer-list-commitment-purchase-analyses-refusals#task#2.

Cause 2 of 3: ListSavingsPlansPurchaseRecommendationGeneration, member recommendationIds — identical divergence.
AWS: recorded behavior only (Smithy: RecommendationIdList member RecommendationId @length(36, 36) and @pattern "^[\\S\\s]{8}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{12}$"). 400 ValidationException, "1 validation error detected: Value '[<element>]' at 'recommendationIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 36, Member must have length greater than or equal to 36, Member must satisfy regular expression pattern: ^[\\S\\s]{8}-...$]".
Emulator: "2 validation errors detected: " with per-element clauses at 'recommendationIds.1.member'.
Why: same as cause 1.
Fix: same validation layer.
Traces: cost-explorer-savings-plans-recommendation-generation-list-validation#task#3.

Cause 3 of 3: ListCostAllocationTags, member tagKeys supplied as an empty list.
AWS: recorded behavior only for the error shape (Smithy: ListCostAllocationTagsRequest.TagKeys targets CostAllocationTagKeyList @length(min 1, max 100)). 400 ValidationException, message "1 validation error detected: Value '[]' at 'tagKeys' failed to satisfy constraint: Member must have length greater than or equal to 1" — the offending value is rendered in list syntax, so an empty list prints as '[]'.
Emulator: same status, code and clause, but renders the value as '0 items'.
Why: the rejected value AWS echoes is the list itself; a client that echoes or matches that value sees a phrase AWS never emits.
Fix: same validation layer — the value renderer for list-typed members must print the list, not an element count.
Traces: cost-allocation-tag-list-filter-validation#task#5.

## Evidence
Cause 1 — expected $.message "1 validation error detected: Value '[a3f9c2e7-41b8-4d06-9e5a-7b2c8d1f40e]' at 'analysisIds' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 36, Member must have length greater than or equal to 36, Member must satisfy regular expression pattern: ^[\\S\\s]{8}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{4}-[\\S\\s]{12}$]"; actual "2 validation errors detected: Value 'a3f9c2e7-41b8-4d06-9e5a-7b2c8d1f40e' at 'analysisIds.1.member' failed to satisfy constraint: Member must have length greater than or equal to 36; Value '...' at 'analysisIds.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[\\S\\s]{8}-...$". Status 400 both.
Cause 2 — same expected/actual shapes at 'recommendationIds' / 'recommendationIds.1.member'.
Cause 3 — expected "...Value '[]' at 'tagKeys' failed to satisfy constraint: Member must have length greater than or equal to 1"; actual "...Value '0 items' at 'tagKeys' ...".
(The element ids in the recordings fill the value slot; the requirement is the error count, the member path, the value rendering and the aggregated clause.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture cost-explorer-list-commitment-purchase-analyses-refusals step task#2 (ListCommitmentPurchaseAnalyses with analysisIds holding one id that is 35 characters long).
3. Compare $.message: the emulator reports two errors at 'analysisIds.1.member' where AWS reports one aggregated error at 'analysisIds'.
4. Repeat for cost-explorer-savings-plans-recommendation-generation-list-validation#task#3 and cost-allocation-tag-list-filter-validation#task#5 (tagKeys: []).
