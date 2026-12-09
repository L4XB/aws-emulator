Issue-Source: trace-sweep-divergence
Issue-Trace: cost-explorer-cost-category-definition-describe-refusals
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-explorer-cost-category-definition-describe-refusals cost-explorer-cost-category-resource-associations-refusals cost-explorer-get-anomalies-request-validation-refusals cost-explorer-get-savings-plans-utilization-details-refusals cost-explorer-get-usage-forecast-period-and-metric-refusals
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|DescribeCostCategoryDefinition|4xx->4xx|$.message
Issue-Key: ce|ListCostCategoryResourceAssociations|4xx->4xx|$.message
Issue-Key: ce|GetAnomalies|4xx->4xx|$.message
Issue-Key: ce|GetSavingsPlansUtilizationDetails|4xx->4xx|$.message
Issue-Key: ce|GetUsageForecast|4xx->4xx|$.message
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# ce ValidationException quotes the Smithy @pattern verbatim instead of AWS's reported pattern

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeCostCategoryDefinition

## Description
When a string member fails its pattern constraint, the emulator interpolates the Smithy model's @pattern literal into the ValidationException message. AWS reports a different literal for several CE members: the ARN members are reported against a ce-scoped, unanchored pattern, and the YearMonthDay date members are reported without the ^...$ anchors. This is per-member, not a blanket rule — for ZonedDateTime and the UUID-shaped id members AWS does quote the anchored form — so the fix is a per-member pattern text, not stripping anchors everywhere. Status 400 and code ValidationException already match; only the quoted pattern inside the message differs. This issue bundles 5 causes.

Cause 1 of 5: DescribeCostCategoryDefinition, member costCategoryArn.
AWS: recorded behavior only for the error shape (ValidationException is not a modeled shape in the CE model; Smithy: the member targets Arn, @length(20, 2048), @pattern "^arn:aws[-a-z0-9]*:[a-z0-9]+:[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+$"). 400, __type "ValidationException", message "1 validation error detected: Value '<value>' at 'costCategoryArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[-a-z0-9]*:(ce):[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+". Fixed text: the template and the pattern literal — note it has NO ^/$ anchors and pins the service segment to the literal group (ce); variable parts: the rejected value and the member path from the request.
Emulator: same status and code, but quotes the model's generic Arn pattern "^arn:aws[-a-z0-9]*:[a-z0-9]+:[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+$".
Why: a client that surfaces or matches AWS's refusal text gets a pattern that permits any service segment, so the message no longer tells the caller that only a ce ARN is accepted, and text assertions fail.
Fix: the ce crate's request-validation layer — the pattern clause must render the service's reported pattern for this member rather than echoing the model trait.
Traces: cost-explorer-cost-category-definition-describe-refusals#task#1 (same cluster: task#2).

Cause 2 of 5: ListCostCategoryResourceAssociations, member costCategoryArn — identical divergence and identical expected/actual pattern literals as cause 1.
AWS: 400 ValidationException quoting "arn:aws[-a-z0-9]*:(ce):[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+".
Emulator: quotes the anchored generic Arn pattern.
Why: same as cause 1.
Fix: same validation layer.
Traces: cost-explorer-cost-category-resource-associations-refusals#task#1.

Cause 3 of 5: GetAnomalies, member dateInterval.startDate.
AWS: recorded behavior only (Smithy: YearMonthDay @pattern "^(\\d{4}-\\d{2}-\\d{2})(T\\d{2}:\\d{2}:\\d{2}Z)?$", @length(0, 40)). 400 ValidationException quoting the pattern WITHOUT anchors: "(\\d{4}-\\d{2}-\\d{2})(T\\d{2}:\\d{2}:\\d{2}Z)?".
Emulator: quotes the anchored model literal "^(\\d{4}-\\d{2}-\\d{2})(T\\d{2}:\\d{2}:\\d{2}Z)?$".
Why: same as cause 1 — the refusal text a client logs or asserts on differs for every malformed date.
Fix: same validation layer.
Traces: cost-explorer-get-anomalies-request-validation-refusals#task#2 (same cluster: task#5).

Cause 4 of 5: GetSavingsPlansUtilizationDetails, member timePeriod.start — same YearMonthDay anchor divergence as cause 3.
AWS: 400 ValidationException quoting "(\\d{4}-\\d{2}-\\d{2})(T\\d{2}:\\d{2}:\\d{2}Z)?".
Emulator: quotes the anchored form.
Why: same as cause 3.
Fix: same validation layer.
Traces: cost-explorer-get-savings-plans-utilization-details-refusals#task#2 (same cluster: task#5).

Cause 5 of 5: GetUsageForecast, member timePeriod.start — same YearMonthDay anchor divergence.
AWS: 400 ValidationException quoting "(\\d{4}-\\d{2}-\\d{2})(T\\d{2}:\\d{2}:\\d{2}Z)?".
Emulator: quotes the anchored form.
Why: same as cause 3.
Fix: same validation layer.
Traces: cost-explorer-get-usage-forecast-period-and-metric-refusals#task#2 (same cluster: task#3).

## Evidence
Cause 1 — expected $.message "1 validation error detected: Value 'costcategory-not-an-arn-value' at 'costCategoryArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[-a-z0-9]*:(ce):[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+"; actual the same sentence ending "...pattern: ^arn:aws[-a-z0-9]*:[a-z0-9]+:[-a-z0-9]*:[0-9]{12}:[-a-zA-Z0-9/:_]+$". Status 400 both.
Cause 2 — same expected/actual pair at 'costCategoryArn' for ListCostCategoryResourceAssociations.
Causes 3-5 — expected "...Member must satisfy regular expression pattern: (\\d{4}-\\d{2}-\\d{2})(T\\d{2}:\\d{2}:\\d{2}Z)?" at 'dateInterval.startDate' / 'timePeriod.start'; actual the same sentence with "^(\\d{4}-\\d{2}-\\d{2})(T\\d{2}:\\d{2}:\\d{2}Z)?$".
(The rejected values in the recordings — 'costcategory-not-an-arn-value', 'first-of-the-month', '2019/01/01' — fill the template's value slot; the requirement is the quoted pattern literal.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture cost-explorer-cost-category-definition-describe-refusals step task#1 (DescribeCostCategoryDefinition with a costCategoryArn that is not an ARN).
3. Compare $.message: the pattern quoted after "Member must satisfy regular expression pattern: " is the model's anchored generic Arn pattern instead of AWS's unanchored ce-scoped pattern.
4. Repeat for each fixture#step in trace_ids; causes 3-5 show the anchored YearMonthDay pattern where AWS reports it unanchored.
