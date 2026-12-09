Issue-Source: trace-sweep-divergence
Issue-Trace: cost-and-usage-request-shape-validation
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-and-usage-request-shape-validation anomaly-monitor-user-tag-limit cost-explorer-get-tags-time-period-and-billing-view-refusals reservation-purchase-recommendation-request-validation cost-explorer-cost-categories-request-validation cost-explorer-cost-and-usage-with-resources-validation cost-explorer-savings-plans-coverage-validation
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|GetCostAndUsage|4xx->4xx|$.message
Issue-Key: ce|UntagResource|4xx->4xx|$.message
Issue-Key: ce|GetTags|4xx->4xx|$.message
Issue-Key: ce|GetReservationPurchaseRecommendation|4xx->4xx|$.message
Issue-Key: ce|GetCostCategories|4xx->4xx|$.Message
Issue-Key: ce|GetCostAndUsageWithResources|4xx->4xx|$.message
Issue-Key: ce|GetSavingsPlansCoverage|4xx->4xx|$.message
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# ce refusal messages use emulator wording where AWS uses its own service text

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCostAndUsage

## Description
The emulator picks the wrong message source for several CE refusals. On four members AWS answers its own hand-written service sentence and the emulator answers the generic Smithy constraint template; on two members it is the reverse (AWS answers the generic template and the emulator answers a hand-written sentence); and on one pagination refusal both are hand-written but the emulator's wording is its own. Status and error code already match in every cause; only the message text diverges. This issue bundles 7 causes.

Cause 1 of 7: GetCostAndUsage with Metrics omitted.
AWS: recorded behavior only for the wording (Smithy: GetCostAndUsageRequest.Metrics is @required, targeting MetricNames). 400, __type "ValidationException", message "Selected metrics cannot be null" — entirely fixed text; the member is not named in the sentence.
Emulator: 400 ValidationException with the generic template "1 validation error detected: Value null at 'metrics' failed to satisfy constraint: Member must not be null".
Why: a client matching or surfacing AWS's refusal sentence for a missing metric list sees a different body.
Fix: GetCostAndUsage's validation in the ce crate — this member's refusal must use the service's own sentence instead of the generic required-member template.
Traces: cost-and-usage-request-shape-validation#task#1 (same cluster: task#3, task#4).

Cause 2 of 7: UntagResource with a resource-tag key containing a character outside the allowed set.
AWS: recorded behavior only for the wording (Smithy: ResourceTagKeyList member ResourceTagKey @length(1, 128) and @pattern "^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$", which is exactly the character set the sentence spells out). 400 ValidationException, message "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @" — entirely fixed text, with no value from the request.
Emulator: the generic template "1 validation error detected: Value '<key>' at 'resourceTagKeys.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$".
Why: same as cause 1; the user-facing explanation of what a tag key may contain is lost.
Fix: UntagResource's validation — use the service's tag-character sentence for this member.
Traces: anomaly-monitor-user-tag-limit#task#9.

Cause 3 of 7: GetTags with a TimePeriod.Start that is not a yyyy-MM-dd date.
AWS: recorded behavior only for the wording (Smithy: TimePeriod is @required and its Start targets YearMonthDay @pattern "^(\\d{4}-\\d{2}-\\d{2})(T\\d{2}:\\d{2}:\\d{2}Z)?$"). 400 ValidationException, message "Start time <value> is invalid. Valid format is: yyyy-MM-dd." — fixed text "Start time" and "is invalid. Valid format is: yyyy-MM-dd." around a value slot holding the start time as the service parsed it; in the recording that slot is empty, which is why two spaces appear between "time" and "is".
Emulator: the generic pattern template naming 'timePeriod.start'.
Why: same as cause 1 — the sentence that tells the caller the accepted date format is not served.
Fix: GetTags' validation — use the service's start-time sentence for this member.
Traces: cost-explorer-get-tags-time-period-and-billing-view-refusals#task#3 (same cluster: task#4, task#5, task#6).

Cause 4 of 7: GetReservationPurchaseRecommendation with a LookbackPeriodInDays outside the enum.
AWS: recorded behavior only for the wording (Smithy: enum LookbackPeriodInDays values SEVEN_DAYS, THIRTY_DAYS, SIXTY_DAYS). 400 ValidationException, message "Invalid LookbackPeriodInDays. Supported value(s): SEVEN_DAYS, THIRTY_DAYS, SIXTY_DAYS" — fixed text; the listed values are the enum's, not request values.
Emulator: the generic template "1 validation error detected: Value '<value>' at 'lookbackPeriodInDays' failed to satisfy constraint: Member must satisfy enum value set: [SEVEN_DAYS, THIRTY_DAYS, SIXTY_DAYS]".
Why: same as cause 1.
Fix: GetReservationPurchaseRecommendation's validation — use the service's "Invalid <member>. Supported value(s): ..." sentence for this member.
Traces: reservation-purchase-recommendation-request-validation#task#2 (same cluster: task#3, task#4).

Cause 5 of 7: GetCostCategories with a NextPageToken the service never issued.
AWS: Smithy: InvalidNextTokenException, @error(client), @httpError(400) defaulted, with a Message member, documented "The pagination token is invalid. Try again without a pagination token." The recording shows 400 with that error type and $.Message "NextPageToken is invalid" — fixed text naming the request member.
Emulator: the same status and error type, but $.Message "Provided token is invalid".
Why: the error type matches, so only callers that read or assert on the message are affected — but the message no longer names the member (NextPageToken) the caller must drop.
Fix: GetCostCategories' pagination-token validation — emit AWS's sentence.
Traces: cost-explorer-cost-categories-request-validation#task#3.

Cause 6 of 7: GetCostAndUsageWithResources with a Granularity outside the enum — the reverse direction.
AWS: recorded behavior only for the wording (Smithy: Granularity is @required here and the enum declares DAILY, MONTHLY, HOURLY). 400 ValidationException with the generic template "1 validation error detected: Value '<value>' at 'granularity' failed to satisfy constraint: Member must satisfy enum value set: [MONTHLY, HOURLY, DAILY]" — note the value set's order is AWS's, not the model's declaration order.
Emulator: its own sentence "Granularity can only be MONTHLY, DAILY or HOURLY".
Why: same as cause 1, in the other direction; a client that parses the "...at '<member>' failed to satisfy constraint..." template to recover the offending member path gets nothing.
Fix: GetCostAndUsageWithResources' validation — drop the hand-written sentence and let the generic constraint template serve this member, in AWS's value-set order.
Traces: cost-explorer-cost-and-usage-with-resources-validation#task#3 (same cluster: task#6).

Cause 7 of 7: GetSavingsPlansCoverage with a Granularity outside the enum — same reverse-direction divergence.
AWS: 400 ValidationException with the generic template at 'granularity' and value set "[MONTHLY, HOURLY, DAILY]".
Emulator: "Granularity can only be MONTHLY, DAILY or HOURLY".
Why: same as cause 6.
Fix: GetSavingsPlansCoverage's validation.
Traces: cost-explorer-savings-plans-coverage-validation#task#2.

## Evidence
Cause 1 — expected $.message "Selected metrics cannot be null"; actual "1 validation error detected: Value null at 'metrics' failed to satisfy constraint: Member must not be null". Status 400 both.
Cause 2 — expected "Tags can only contain letters, numbers, spaces, and the following special characters: _ . : / = + - @"; actual "1 validation error detected: Value 'probe#key' at 'resourceTagKeys.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: ^([\\p{L}\\p{Z}\\p{N}_.:/=+\\-@]*)$".
Cause 3 — expected "Start time  is invalid. Valid format is: yyyy-MM-dd." (empty value slot, hence the double space); actual "1 validation error detected: Value '2019/01/01' at 'timePeriod.start' failed to satisfy constraint: Member must satisfy regular expression pattern: ^(\\d{4}-\\d{2}-\\d{2})(T\\d{2}:\\d{2}:\\d{2}Z)?$".
Cause 4 — expected "Invalid LookbackPeriodInDays. Supported value(s): SEVEN_DAYS, THIRTY_DAYS, SIXTY_DAYS"; actual "1 validation error detected: Value 'NINETY_DAYS' at 'lookbackPeriodInDays' failed to satisfy constraint: Member must satisfy enum value set: [SEVEN_DAYS, THIRTY_DAYS, SIXTY_DAYS]".
Cause 5 — expected $.Message "NextPageToken is invalid"; actual "Provided token is invalid".
Causes 6 and 7 — expected "1 validation error detected: Value 'WEEKLY' at 'granularity' failed to satisfy constraint: Member must satisfy enum value set: [MONTHLY, HOURLY, DAILY]"; actual "Granularity can only be MONTHLY, DAILY or HOURLY".
(The rejected values quoted here — 'probe#key', '2019/01/01', 'NINETY_DAYS', 'WEEKLY' — are the recordings' inputs filling the templates' value slots; the fixed wording and which source the message comes from are the requirement.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture cost-and-usage-request-shape-validation step task#1 (GetCostAndUsage with Metrics omitted) and compare $.message against the recorded "Selected metrics cannot be null".
3. Replay anomaly-monitor-user-tag-limit#task#9, cost-explorer-get-tags-time-period-and-billing-view-refusals#task#3 and reservation-purchase-recommendation-request-validation#task#2: each returns the generic constraint template where AWS returns its own sentence.
4. Replay cost-explorer-cost-categories-request-validation#task#3 for the pagination-token wording, and cost-explorer-cost-and-usage-with-resources-validation#task#3 / cost-explorer-savings-plans-coverage-validation#task#2 for the reverse case (emulator sentence where AWS returns the constraint template).
