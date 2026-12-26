Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.computeoptimizerautomation#ComputeOptimizerAutomationService
Issue-Commit: d09636270067eff7204f94952a15e8f778a37e8d

# A RestartNeeded or LookBackPeriodInDays filter value the crate itself reads as "no comparand at all" is served an authoritative empty page instead of being refused

_Filed: 2026-12-23T02:44:33Z_
_Operation: ListRecommendedActions | Class: validation_

> _Note: this issue was identified against the code base at commit `d09636270067eff7204f94952a15e8f778a37e8d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`RecommendedActionFilter$values` documents a closed value set for the `RestartNeeded` dimension ("Specify `true` or `false`") and a form for `LookBackPeriodInDays` ("Specify a number of days, such as `14`"). The handler's filter evaluator reads both dimensions through readers that answer `None` for text naming neither — and the crate's own doc for those readers says such a value "is no comparand at all" — and then DROPS that value with `filter_map` before the membership test. The result is that `{"name":"RestartNeeded","values":["yes"]}` (or `{"name":"LookBackPeriodInDays","values":["fourteen"]}`) is answered HTTP 200 with `recommendedActions: []` and no `nextToken`.

That is precisely the outcome this crate's single home for filter-value judgement (`filters_violation`) says the refusal exists to prevent: "the request is refused rather than answered with an empty page that reads as an authoritative result set — the one outcome a caller cannot tell apart from 'the account holds nothing like that'". The crate already enforces that rule on the sibling event listings' `EventStatus` dimension (`documented_event_filter_values`), but wires `RecommendedActionFilter` to `no_documented_filter_values`, whose own doc claims that member "enumerates valid values for none of [its dimensions]" — a claim the model's `RestartNeeded` sentence ("Specify `true` or `false`") contradicts.

The same selection is shared with `ListRecommendedActionSummaries` (both operations build it through `RecommendedActionSelection::resolve`), where the consequence is worse: that operation always emits its one aggregate row, so an unsatisfiable filter value is answered with an authoritative `recommendedActionCount: 0` total. One fix in `filters_violation`/`documented_filter_values` covers both operations.

## Evidence

Smithy, `smithy_query(query="doc",shape="RecommendedActionFilter",member="values")`:
  "<dt>RestartNeeded</dt> <dd> <p>Matches recommended actions based on whether implementing them requires a resource restart. Specify <code>true</code> or <code>false</code>.</p> </dd>"
  "<dt>LookBackPeriodInDays</dt> <dd> <p>Matches when the lookback period of the recommended action equals the value. Specify a number of days, such as <code>14</code>.</p> </dd>"

The crate's own rule, services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/src/state.rs:898-909 (`filters_violation` doc):
  "Why this listing's `filters` cannot narrow it, if they cannot: one of them carries no value to select on, or one carries a value its own member documents as not valid for the dimension it selects on. ... so EITHER of those states a condition nothing can satisfy: the request is refused rather than answered with an empty page that reads as an authoritative result set — the one outcome a caller cannot tell apart from \"the account holds nothing like that\"."

The crate already knows such a value compares against nothing — state.rs:884-889 and state.rs:891-896:
  "/// The number a `LookBackPeriodInDays` filter value names: its decimal rendering, read past surrounding whitespace. A value naming no number is no comparand at all."
  "/// The boolean a `RestartNeeded` filter value names, read past surrounding whitespace and without regard to case ... A value naming no boolean is no comparand at all."

…and silently drops it instead of refusing — state.rs:4408-4429 (`recommended_action_matches_filters`):
  "            \"LookBackPeriodInDays\" => { ... return filter.values.iter().filter_map(|value| look_back_period_filter_value(value)).any(|wanted| wanted == days); }"
  "            \"RestartNeeded\" => { ... return filter.values.iter().filter_map(|value| restart_needed_filter_value(value)).any(|wanted| wanted == restart_needed); }"
(`filter_map` removes the unreadable value, so `.any(..)` runs over an empty iterator and answers `false` for every action — an empty 200 page.)

The wiring that exempts this filter shape, state.rs:769-773:
  "impl_selection_filter!(\n    AutomationEventFilter => documented_event_filter_values,\n    Filter => no_documented_filter_values,\n    RecommendedActionFilter => no_documented_filter_values,\n);"

and the stated reason it rests on, state.rs:799-812, which the model sentence above contradicts:
  "/// `RecommendedActionFilter$values` documents how each of its dimensions is matched — exactly, anywhere inside a composite, as \"a number of days\", as `true` or `false` ... and enumerates valid values for none of them."

Sibling that DOES enforce the rule, state.rs:792-797:
  "fn documented_event_filter_values(name: &str) -> Option<&'static [&'static str]> {\n    match name {\n        \"EventStatus\" => Some(EVENT_STATUS_VALUES),\n        _ => None,\n    }\n}"

Handler entry point, src/ops/list_recommended_actions.rs:198-202, which routes the whole judgement through the shared selection:
  "let selection = crate::state::RecommendedActionSelection::resolve(&filters, input.organizational_unit_ids.as_deref()).map_err(invalid_parameter)?;"
and src/state/recommended_action_selection.rs:67-69: "if let Some(report) = filters_violation(filters) { return Err(report); }"

Test coverage: tests/all/documented_filter_value_sets.rs pins the EventStatus side (`an_out_of_set_event_status_filter_value_is_refused`, lines 250-291) and asserts the exempt side only for `ResourceType` and `RecommendedActionType` (lines 410-421) — neither `RestartNeeded` nor `LookBackPeriodInDays` is covered by any row, so no test pins the behaviour reported here; only the now-contradicted doc comment at state.rs:799-812 does.

## Steps to Reproduce

1. Start the emulator and opt the served account in (`UpdateEnrollmentConfiguration` with `{"status":"Active"}`), which records the account's recommended-action inventory.
2. Confirm the inventory is non-empty: `POST /` with `X-Amz-Target: ComputeOptimizerAutomationService.ListRecommendedActions` and body `{}` — several `recommendedActions` are reported.
3. Call `ListRecommendedActions` with `{"filters":[{"name":"RestartNeeded","values":["yes"]}]}`. Observed: HTTP 200 with `recommendedActions: []` and no `nextToken`. Expected by the crate's own `filters_violation` rule (state.rs:898-909) and by the model's "Specify `true` or `false`": HTTP 400 `InvalidParameterValueException`, as the EventStatus analogue already answers.
4. Call `ListRecommendedActions` with `{"filters":[{"name":"LookBackPeriodInDays","values":["fourteen"]}]}`. Observed: the same authoritative empty 200.
5. Call `ListRecommendedActionSummaries` with `{"filters":[{"name":"RestartNeeded","values":["yes"]}]}`. Observed: HTTP 200 with the single aggregate row reporting `recommendedActionCount: 0` — an authoritative total for a condition nothing can satisfy.
6. Contrast with `ListAutomationEvents` and `{"filters":[{"name":"EventStatus","values":["Done"]}]}`, which is refused HTTP 400 `InvalidParameterValueException` by the same shared helper.
