Issue-Source: trace-sweep-divergence
Issue-Trace: cost-explorer-cost-categories-request-validation
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-explorer-cost-categories-request-validation cost-explorer-get-anomaly-monitors-request-validation-refusals cost-explorer-get-anomaly-subscriptions-refusals
Issue-Shape-Id: com.amazonaws.costexplorer#AWSInsightsIndexService
Issue-Key: ce|GetCostCategories|4xx->2xx|$.__type
Issue-Key: ce|GetCostCategories|4xx->2xx|$.message
Issue-Key: ce|GetCostCategories|4xx->2xx|status
Issue-Key: ce|GetAnomalyMonitors|4xx->2xx|$.__type
Issue-Key: ce|GetAnomalyMonitors|4xx->2xx|$.message
Issue-Key: ce|GetAnomalyMonitors|4xx->2xx|status
Issue-Key: ce|GetAnomalySubscriptions|4xx->2xx|$.__type
Issue-Key: ce|GetAnomalySubscriptions|4xx->2xx|$.message
Issue-Key: ce|GetAnomalySubscriptions|4xx->2xx|status
Issue-Commit: 3efba09b287edd9e77306631dfb3fa9d706149e5

# ce accepts invalid identifiers and time periods with 200 instead of refusing ValidationException

> _Note: this issue was identified against the code base at commit `3efba09b287edd9e77306631dfb3fa9d706149e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetCostCategories

## Description
Three read paths perform no validation at all for an input AWS refuses: the emulator answers 200 with a normal result body where AWS answers 400 ValidationException. These are the most damaging divergences in the corpus, because a caller gets a successful-looking (and empty/meaningless) result instead of being told its request is invalid. This issue bundles 3 causes.

Cause 1 of 3: GetCostCategories with a TimePeriod whose end lies past the beginning of next month.
AWS: recorded behavior only for this window rule (the CE Smithy model declares no ValidationException shape and states no bound on TimePeriod beyond DateInterval being required and its Start/End matching YearMonthDay; the restriction that the queried window may not extend past the start of next month is the service's own). 400, __type "ValidationException", message "end date past the beginning of next month" — entirely fixed text, with no value from the request.
Emulator: 200 with a GetCostCategories result body; no __type and no message at all.
Why: a client querying a window that reaches into the future believes the (empty or partial) answer is authoritative cost data for that range instead of learning its window is out of bounds — a silent wrong answer rather than a refusal.
Fix: GetCostCategories' validation in the ce crate — add the time-period upper-bound check and refuse with AWS's validation error.
Traces: cost-explorer-cost-categories-request-validation#task#1.

Cause 2 of 3: GetAnomalyMonitors with a MonitorArnList entry that is not a monitor ARN.
AWS: recorded behavior only (Smithy: MonitorArnList targets Values, whose entries carry no ARN pattern, so the shape rule is the service's own; the operation models UnknownMonitorException @httpError(404) for a monitor that does not exist). 400, __type "ValidationException", message "Invalid MonitorArn specified" — fixed text.
Emulator: 200 with an AnomalyMonitors list; no error members.
Why: a caller filtering by a mistyped ARN receives an answer (typically an empty or unfiltered list) and concludes the monitor does not exist, instead of learning the filter argument is malformed.
Fix: GetAnomalyMonitors' validation — check each MonitorArnList entry's shape before serving the list.
Traces: cost-explorer-get-anomaly-monitors-request-validation-refusals#task#4.

Cause 3 of 3: GetAnomalySubscriptions with a malformed subscription or monitor reference.
AWS: recorded behavior only (Smithy: SubscriptionArnList targets Values and MonitorArn targets GenericString @pattern "^[\\S\\s]*$"; UnknownSubscriptionException is modeled @httpError(404) for a missing subscription). 400, __type "ValidationException", message "Invalid SubscriptionArn or MonitorArn specified" — fixed text covering both members.
Emulator: 200 with an AnomalySubscriptions list; no error members.
Why: same as cause 2 — a malformed filter reads as "nothing matched".
Fix: GetAnomalySubscriptions' validation — check the shape of SubscriptionArnList entries and of MonitorArn before serving the list.
Traces: cost-explorer-get-anomaly-subscriptions-refusals#task#1.

## Evidence
Cause 1 — expected status 400 with $.__type "ValidationException" and $.message "end date past the beginning of next month"; actual status 200 with both members absent.
Cause 2 — expected status 400 with $.__type "ValidationException" and $.message "Invalid MonitorArn specified"; actual status 200 with both members absent.
Cause 3 — expected status 400 with $.__type "ValidationException" and $.message "Invalid SubscriptionArn or MonitorArn specified"; actual status 200 with both members absent.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture cost-explorer-cost-categories-request-validation step task#1 (GetCostCategories whose TimePeriod.End is past the beginning of next month) — the emulator answers 200 where the recording is 400 ValidationException.
3. Replay cost-explorer-get-anomaly-monitors-request-validation-refusals#task#4 (GetAnomalyMonitors with a malformed MonitorArnList entry) — 200 instead of 400.
4. Replay cost-explorer-get-anomaly-subscriptions-refusals#task#1 (GetAnomalySubscriptions with a malformed SubscriptionArn/MonitorArn) — 200 instead of 400.
