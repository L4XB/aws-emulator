Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: pi.get-resource-metrics-filter-key-over-256-chars-rejected pi.get-resource-metrics-group-by-dimensions-over-ten-or-off-pattern-rejected
Issue-Shape-Id: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Key: pi|GetResourceMetrics|NotImplemented
Issue-Key: pi.get-resource-metrics-group-by-dimensions-over-ten-or-off-pattern-rejected|run#13|AssertionError|assert got == _DIMENSIONS_REFUSED, f"expected a '!' in a dimension refused by its pattern, got {got!r}"
Issue-Finder-Service: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Trace-Services: com.amazonaws.pi#PerformanceInsightsv20180227
Issue-Commit: 511b1d820617fb2826069ca12b2dbbfc2cd85776

# pi: 2 net-new causes in GetResourceMetrics — MetricQuery.Filter answers 501 NotImplemented, and a pattern-violating GroupBy.Dimensions entry is reported at the member path instead of the list path

> _Note: this issue was identified against the code base at commit `511b1d820617fb2826069ca12b2dbbfc2cd85776`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceMetrics

## Description
Two distinct root causes in the Performance Insights GetResourceMetrics request path. Both are grounded in failing behavioral checks of the `pi` service and both live in the same handler, but they are independent defects and each must be closed on its own.

Cause 1 of 2: a MetricQuery carrying a non-empty `Filter` is refused with HTTP 501 NotImplemented instead of being served.
Failing check: pi.get-resource-metrics-filter-key-over-256-chars-rejected
  AWS: Smithy — GetResourceMetrics.MetricQueries targets MetricQuery, whose `Filter` member targets MetricQueryFilterMap (key SanitizedString, @length 0..256, @pattern ^[a-zA-Z0-9-_\.:/*:/*)( ]+$ as modeled; value RequestString, @length 0..256, @pattern \S). MetricQuery's own documentation states a query may "return only those data points that match your criteria (Filter)", so Filter is a normal, modeled part of the request and AWS answers it with a 200. Recorded behavior for the refusal classes the check exercises: a Filter key that is 256 characters and pattern-legal but is not a dimension the data source publishes is refused with HTTP 400 `InvalidArgumentException`, message "The specified dimension is not a known dimension" (fixed text, no variable part); a key of 257 characters, or an empty key, violates the key shape's constraints and is refused by request validation with HTTP 400 `ValidationException`, message "Validation error(s) detected: Value at 'metricQueries.1.member.filter' failed to satisfy constraints." — the fixed text is "Validation error(s) detected: Value at '" ... "' failed to satisfy constraints." and the quoted path is built from the request (the 1-based index of the offending MetricQueries element and the member that failed, here `filter`).
  Emulator: every GetResourceMetrics whose MetricQuery has a non-empty Filter is refused with HTTP 501, error code `NotImplemented`, message "operation GetResourceMetrics with MetricQuery.Filter is scaffolded but not implemented in this emulator". The handler does this deliberately and unconditionally before any window arithmetic, so neither the accepted filtered query nor either of the two refusal classes above can ever be observed.
  Why: a client that narrows a metric query by dimension — the documented way to ask Performance Insights for the load of one wait-event type, one SQL id or one host — gets a 501 for a request AWS answers with a 200, and gets `NotImplemented` where AWS returns `InvalidArgumentException` or `ValidationException`, so neither the success path nor the error-handling path of any Filter-using client can be exercised against this emulator.
  Fix: the GetResourceMetrics handler — remove the scaffold refusal for `MetricQuery.Filter`, apply the filter when selecting the sampled sessions a grouped/ungrouped series is computed from (the same selection DescribeDimensionKeys already performs), and classify a pattern-legal unknown filter key as the modeled InvalidArgumentException while leaving a key outside the key shape's length/pattern to request validation.

Cause 2 of 2: a GroupBy.Dimensions entry that violates the element shape's pattern is reported with a member-level path, where AWS reports the list-level path.
Failing check: pi.get-resource-metrics-group-by-dimensions-over-ten-or-off-pattern-rejected
  AWS: Smithy — DimensionGroup.Dimensions targets SanitizedStringList with @length 1..10, whose element is SanitizedString with @length 0..256 and @pattern ^[a-zA-Z0-9-_\.:/*)( ]+$ (so '!' is outside the element pattern). Recorded behavior: a Dimensions list holding one entry with a '!' is refused with HTTP 400 `ValidationException`, message "Validation error(s) detected: Value at 'metricQueries.1.member.groupBy.dimensions' failed to satisfy constraints." — the same fixed wrapper text as above, with the quoted path naming the LIST member `...groupBy.dimensions`, not the offending element. The emulator already produces exactly that path for the list's own @length violations (an empty list and an eleven-entry list both pass this check), so only the element-pattern case diverges.
  Emulator: for the '!' entry it answers HTTP 400 `ValidationException` with message "Validation error(s) detected: Value at 'metricQueries.1.member.groupBy.dimensions.1.member' failed to satisfy constraints." — the path is extended with the element index and `.member`.
  Why: the quoted path is the only machine-readable part of this refusal. A client (or a test) that matches on AWS's path to decide which request member to correct sees an unrecognised, deeper path and cannot attribute the failure; two logically identical refusals of the same member (length vs pattern) also report at two different paths, which AWS does not do.
  Fix: the request-validation/constraint-reporting layer for this operation's input — report an element-pattern violation inside DimensionGroup.Dimensions at the list member's path, the same path the list's length violations already report at, instead of appending the element index and `.member`.

## Evidence
Cause 1 — pi.get-resource-metrics-filter-key-over-256-chars-rejected
  Expected (AWS, per the check's recorded expectations):
    * GetResourceMetrics with MetricQueries=[{Metric: db.load.avg, GroupBy: {Group: db.wait_event}, Filter: {"db.wait_event.type": "CPU"}}] -> HTTP 200 with a MetricList containing the {"Metric": "db.load.avg"} total.
    * Filter key of 256 pattern-legal characters -> ("InvalidArgumentException", "The specified dimension is not a known dimension", 400)
    * Filter key of 257 characters, or "" -> ("ValidationException", "Validation error(s) detected: Value at 'metricQueries.1.member.filter' failed to satisfy constraints.", 400)
  Actual (emulator):
    botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the GetResourceMetrics operation: operation GetResourceMetrics with MetricQuery.Filter is scaffolded but not implemented in this emulator  (HTTP 501)
    — raised on the FIRST, accepted filtered query, so the two refusal classes are never reached.

Cause 2 — pi.get-resource-metrics-group-by-dimensions-over-ten-or-off-pattern-rejected
  Request: GetResourceMetrics(ServiceType=RDS, Identifier=<DbiResourceId>, MetricQueries=[{Metric: "db.load.avg", GroupBy: {Group: "db.wait_event", Dimensions: ["db.wait_event.type!"]}}], StartTime=now-10m, EndTime=now, PeriodInSeconds=60)
  Expected: ('ValidationException', "Validation error(s) detected: Value at 'metricQueries.1.member.groupBy.dimensions' failed to satisfy constraints.", 400)
  Actual:   ('ValidationException', "Validation error(s) detected: Value at 'metricQueries.1.member.groupBy.dimensions.1.member' failed to satisfy constraints.", 400)
  AssertionError: expected a '!' in a dimension refused by its pattern, got ('ValidationException', "Validation error(s) detected: Value at 'metricQueries.1.member.groupBy.dimensions.1.member' failed to satisfy constraints.", 400)
  The same check's empty-list and eleven-entry cases PASS with the list-level path, so the divergence is confined to the element-pattern case.

## Steps to Reproduce
Shared setup (both causes): create a postgres DB instance with EnablePerformanceInsights=true (db.t3.medium, a two-AZ DB subnet group), wait for it to read `available`, and take its DbiResourceId (shaped db-<ID>).

Cause 1:
1. pi.get_resource_metrics(ServiceType="RDS", Identifier=<DbiResourceId>, MetricQueries=[{"Metric": "db.load.avg", "GroupBy": {"Group": "db.wait_event"}, "Filter": {"db.wait_event.type": "CPU"}}], StartTime=now-10min, EndTime=now, PeriodInSeconds=60).
2. Observe HTTP 501 NotImplemented instead of a 200 carrying the db.load.avg series.
3. Repeat with the Filter key replaced by "db." + "w"*253 (256 chars): expect 400 InvalidArgumentException "The specified dimension is not a known dimension".
4. Repeat with that key plus one more character (257 chars), and with "": expect 400 ValidationException "Validation error(s) detected: Value at 'metricQueries.1.member.filter' failed to satisfy constraints.".

Cause 2:
1. pi.get_resource_metrics(ServiceType="RDS", Identifier=<DbiResourceId>, MetricQueries=[{"Metric": "db.load.avg", "GroupBy": {"Group": "db.wait_event", "Dimensions": ["db.wait_event.type!"]}}], StartTime=now-10min, EndTime=now, PeriodInSeconds=60).
2. Read Error.Code, Error.Message and ResponseMetadata.HTTPStatusCode from the ClientError.
3. Compare with the same call sending Dimensions=[] (parameter_validation disabled) and Dimensions=<eleven entries>, which both report at 'metricQueries.1.member.groupBy.dimensions'.
