Issue-Source: trace-sweep-divergence
Issue-Trace: cost-optimization-hub-efficiency-metrics-max-results-bounds
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cost-optimization-hub-efficiency-metrics-max-results-bounds
Issue-Shape-Id: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Key: cost-optimization-hub|ListEfficiencyMetrics|4xx->4xx|$.fields[*]
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Trace-Services: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: 2013aa8dc5129bd9efcbb05fec2b949e887eab8a

# ListEfficiencyMetrics omits the maxResults range violation when another member is also invalid

> _Note: this issue was identified against the code base at commit `2013aa8dc5129bd9efcbb05fec2b949e887eab8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListEfficiencyMetrics

## Description
One cause, filed as one issue.

Cause 1 of 1: `ListEfficiencyMetrics` does not report an out-of-range `maxResults` in the 400 `ValidationException` when a second member of the same request is also invalid, so for that class of request the operation's own page-size bound is never reported at all (fixture cost-optimization-hub-efficiency-metrics-max-results-bounds, step task#5).

  AWS: Smithy (model services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/smithy-model/com-amazonaws-costoptimizationhub-costoptimizationhubservice.json): ListEfficiencyMetrics.maxResults targets MaxResults but carries its OWN @range {min: 0, max: 1000}, which overrides the targeted shape's narrower range; granularity targets the GranularityType enum and is @required; the operation models ValidationException with @httpError 400. AWS accumulates EVERY invalid member of a request into one `fields` list rather than stopping at the first: the recorded response is HTTP 400, ValidationException, with fields = [{"fieldName": "maxResults", "message": "Member must have value less than or equal to 1000"}, {"fieldName": "granularity", "message": "Member must satisfy enum value set: [Monthly, Daily]"}]. The first entry's fixed text is `Member must have value less than or equal to <max>`; its only variable part is the upper bound, taken from the member's declared @range (1000 for this operation) — it is not a value from any one recording. Likewise fieldName is the offending member's name from the request.

  Emulator: HTTP 400 ValidationException with a SINGLE fields entry, {"fieldName": "granularity", "message": "Member must satisfy enum value set: [Daily, Monthly]"}. The maxResults entry is absent entirely — replay reports `$.fields[0]: missing (expected {'fieldName': 'maxResults', 'message': 'Member must have value less than or equal to 1000'}, got {'fieldName': 'granularity', ...})`, i.e. AWS returned two entries and the emulator returned one.

  Why: the request violates two rules and the refusal names one, so a client that corrects every member the refusal names and retries is refused a second time for a member it was never told about — the usual fix-and-retry loop does not converge in one round trip. The omission is structural rather than cosmetic: because the member-level bound is only checked after the pre-dispatch constraint walk has already answered, any request that trips a model-declared constraint has its 0..1000 page-size bound go unenforced and unreported.

  Fix: the split between the pre-dispatch constraint walk and this operation's handler-side checks. `InModelledEnvelope::run` (services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/src/service.rs:261-277) builds the walk's violations via `refused_by` and RETURNS the `validation_exception` refusal before `self.operation.run(...)` is ever awaited, while the operation's own @range is checked only inside the handler (src/ops/list_efficiency_metrics.rs:234-242, via `crate::service::out_of_range`). The member-level bound must be collected alongside the walk's violations so one response carries both, with the maxResults entry ordered ahead of the granularity entry as AWS orders them.

  Relation to already-open issues: the open issue "Input value domains diverge: resourceTypes rejects values AWS accepts and the maxResults bound never reports" (20261229T203718Z-cost-optimization-hub-input-value-domains-diverge-resourcetypes-rejects-values-aws.md) describes this same behaviour as its Cause 2, but its replay pointer lists only the bare fixture id `cost-optimization-hub-efficiency-metrics-max-results-bounds` with no `#step` half, so that cause carries no resolvable replay key and this step comes back unowned on replay (owned_by: []). This issue exists to carry the binding `cost-optimization-hub-efficiency-metrics-max-results-bounds#task#5` so the fix is actually gated on re-replaying it. The enum-value ORDERING difference visible in the granularity entry ([Daily, Monthly] vs [Monthly, Daily]) is a separate, already-filed declaration-order fault and is NOT part of this cause.

  Traces: cost-optimization-hub-efficiency-metrics-max-results-bounds#task#5.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout: 16 fixtures, 80 steps, 78 passed, 2 mismatched, score 97.5%, emulator_up=true, bootstrap_signal=false.

Divergence cluster (verdict=mismatch, service=cost-optimization-hub, operation=ListEfficiencyMetrics, expected_status=400, actual_status=400, stub_path="", owned_by=[]):
  fixture_id: cost-optimization-hub-efficiency-metrics-max-results-bounds
  step_key:   task#5
  affected:   cost-optimization-hub-efficiency-metrics-max-results-bounds#task#5 (affected_count 1)
  detail:     $.fields[0]: missing (expected {'fieldName': 'maxResults', 'message': 'Member must have value less than or equal to 1000'}, got {'fieldName': 'granularity', 'message': 'Member must satisfy enum value set: [Monthly, Daily]'})

Expected (recorded AWS) body, fields list:
  [0] {"fieldName": "maxResults",   "message": "Member must have value less than or equal to 1000"}
  [1] {"fieldName": "granularity",  "message": "Member must satisfy enum value set: [Monthly, Daily]"}
Actual (emulator) body, fields list:
  [0] {"fieldName": "granularity",  "message": "Member must satisfy enum value set: [Daily, Monthly]"}
  (no second entry)

Model evidence: smithy_query(query="operation", operation="ListEfficiencyMetrics") reports input member maxResults with range {min: 0, max: 1000} and errors including ValidationException (client, httpError 400) — the 1000 in AWS's message is this member-level @range, not the MaxResults shape's own bound.

Code sites in the current checkout (services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice):
  src/service.rs:261-277  — InModelledEnvelope::run returns the walk's refusal before the handler runs
  src/service.rs:295-311  — refused_by, the pre-dispatch constraint walk
  src/ops/list_efficiency_metrics.rs:234-242 — the maxResults @range check, reachable only inside handle()

## Steps to Reproduce
1. git_clone() the repo and boot the emulator built from that checkout.
2. Call ListEfficiencyMetrics with maxResults above the operation's bound (e.g. 1001) AND granularity set to a value outside the GranularityType enum, with the required timePeriod supplied.
3. AWS answers 400 ValidationException with TWO fields entries, maxResults ("Member must have value less than or equal to 1000") first and granularity second. The emulator answers 400 with the granularity entry only; the maxResults entry is missing.
4. For contrast, send the same request with a valid granularity: the emulator does report the maxResults bound, confirming the bound is only dropped when the pre-dispatch constraint walk already found a violation.
5. Or re-run replay_wire_corpus() and inspect fixture cost-optimization-hub-efficiency-metrics-max-results-bounds, step task#5.
