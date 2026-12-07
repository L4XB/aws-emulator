Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
Issue-Shape-Id: com.amazonaws.bcmdashboards#AWSBCMDashboardsService
Issue-Key: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected|run#4|AssertionError|assert message == (
Issue-Commit: c3452dc29dbaaa2d8fb39c95785f85b542049728

# bcm-dashboards: ListDashboards @range ValidationException message omits the rejected value position

> _Note: this issue was identified against the code base at commit `c3452dc29dbaaa2d8fb39c95785f85b542049728`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListDashboards

## Description
ONE root cause (Cause 1 of 1). Related but NOT covered by open issue 20261022T215638Z-bcm-dashboards-dashboardname-pattern-unenforced-constraint-not-found.md: that issue's Cause 2 is the @length violation message on CreateDashboard.widgets, where the value position IS rendered but holds a placeholder ('21 items'). This cause is a different operation and a different constraint kind (@range on an integer), where the value position is omitted from the message ENTIRELY. The suite did not mark this check as owned by that issue.

=== Cause 1 of 1: ListDashboards' numeric @range ValidationException message drops the "Value '<rejected value>' " segment ===
AWS: Smithy (services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/smithy-model/com-amazonaws-bcmdashboards-awsbcmdashboardsservice.json) — ListDashboards.maxResults targets MaxResults, an integer with @range min 1 max 100 and @default 20; the operation models ValidationException (HTTP 400). A maxResults above the documented range is refused with code `ValidationException` at HTTP 400, and the message follows AWS's standard request-derived constraint template for a numeric upper-bound violation:
  "1 validation error detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must have value less than or equal to <max>"
Fixed text: "1 validation error detected: Value '", "' at '", "' failed to satisfy constraint: Member must have value less than or equal to ". Variable parts, all taken from the request and the model: <value> is the rejected integer the client sent, <member> is the input member path ('maxResults'), <max> is the member's modeled @range max (100). The example recorded with maxResults=101 therefore reads "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"; 101 is a request value filling the template, not part of it.
Emulator: the refusal itself is correct — the call is rejected with code `ValidationException` (HTTP 400) and the member path and bound are right — but the message is emitted WITHOUT the value segment: "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100". The "Value '<value>'" clause collapses to the bare word "Value". The positive control in the same check (maxResults=100) succeeds, so the bound itself is enforced at the right edge; only the message text diverges.
Why: the constraint message is deterministic and request-derived, so clients, SDK wrappers and test suites that surface or parse the offending value out of a ValidationException (to tell the user WHICH input was rejected) read a message that names no value at all. Any assertion on AWS's exact ValidationException text fails against the emulator, and operators debugging a 400 lose the one piece of information that identifies the bad input.
Fix: the boundary/constraint-violation message formatter in this service's request-validation layer (the layer ListDashboards' handler doc at services/service-com-amazonaws-bcmdashboards-awsbcmdashboardsservice/src/ops/list_dashboards.rs:9-10 and :178-179 defers the @range 1..100 check to) — for numeric @range violations it must render the rejected member value in the value position, exactly as the @length formatter path does, instead of emitting the template with an empty value slot.
Traces: bcm-dashboards.list-dashboards-max-results-out-of-range-rejected

## Evidence
Suite: simparity-behavioral-aws-v1 — bcm-dashboards 25/26 passed (96%), 1 failed.

[mismatch] bcm-dashboards.list-dashboards-max-results-out-of-range-rejected
Call: list_dashboards(maxResults=101)
  Code/status: ValidationException / HTTP 400 — MATCHES AWS.
  Expected message (AWS template, value from the request): "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Actual message:                                          "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100"
  Diff: the "'<rejected value>' " segment after "Value" is absent.
Assertion site: check_bcm_dashboards_list_dashboards_max_results_out_of_range_rejected.py:19 (assert message == ...).
Positive control in the same check: list_dashboards(maxResults=100) returns a response containing 'dashboards' — passes, so the 1..100 bound is enforced correctly and only the message text diverges.
Model: ListDashboards.maxResults -> MaxResults, integer, range {min:1,max:100}, default 20; errors include ValidationException (httpError 400).

## Steps to Reproduce
1. Boot the emulator and point a botocore client at the bcm-dashboards endpoint.
2. Call list_dashboards(maxResults=101) (any value above the modeled @range max of 100).
3. Catch the ClientError and read response['Error']['Code'] and ['Message'].
   Expected: Code == 'ValidationException', HTTP 400, Message == "1 validation error detected: Value '101' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100".
   Observed: correct code/status, but Message == "1 validation error detected: Value at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 100" (no value segment).
4. Repeat with a different out-of-range value (e.g. maxResults=5000) to confirm the value is never rendered, not merely wrong.
5. Control: call list_dashboards(maxResults=100) — succeeds and returns a 'dashboards' key, so the bound is enforced at the right edge.
