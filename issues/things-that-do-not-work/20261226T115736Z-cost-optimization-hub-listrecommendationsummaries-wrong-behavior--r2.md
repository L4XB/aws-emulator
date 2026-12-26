Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.costoptimizationhub#CostOptimizationHubService
Issue-Commit: ece91269dcdb48e524cddbdbbe191ea30a1d1824

# savingsPercentage reports a figure for a request that filters by nothing, although the member's own note says the metric is only supported when filtering by Region, account ID, or tags

_Filed: 2026-12-26T11:57:36Z_
_Operation: ListRecommendationSummaries | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `ece91269dcdb48e524cddbdbbe191ea30a1d1824`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListRecommendationSummaries` decides whether `metrics.savingsPercentage` carries a figure or the "not supported" description from `savings_percentage_is_defined(filter)`. That helper answers `true` for a request that carries NO `filter` at all (and for an empty `filter` object, since none of the five members it inspects is set), so an unfiltered summary is answered with a computed percentage.

The model's note on the member states the opposite rule: the metric "is only supported when filtering by Region, account ID, or tags". A request that filters by nothing is not filtering by Region, by account ID or by tags, so the figure the handler reports for it is a measurement the member documents as unavailable for that view. The crate quotes that very sentence two lines above the code that breaks it — `SAVINGS_PERCENTAGE_FILTER_UNSUPPORTED`'s doc comment names the note as the rule it implements — and the handler then treats "no narrowing at all" as the supported case rather than as a view the metric is not defined over.

The effect is confined to the `metrics.savingsPercentage` member of an unfiltered (or empty-filter) request made by an account whose effective `savingsEstimationMode` is `AfterDiscounts`; every other member of the response is unaffected.

## Evidence

Model sentence (it states the behaviour, not a field meaning) — `smithy_query(query="shape", shape="SummaryMetricsResult")`, member `savingsPercentage`:
```
"savingsPercentage": {"target": "String", "doc": "<p>The savings percentage based on your Amazon Web Services spend over the past 30 days.</p> <note> <p>Savings percentage is only supported when filtering by Region, account ID, or tags.</p> </note>"}
```

The code that answers the opposite — `services/service-com-amazonaws-costoptimizationhub-costoptimizationhubservice/src/ops/list_recommendation_summaries.rs:463-476`:
```
/// Whether the `savingsPercentage` metric is defined over the requested view:
/// the metric is a share of the account's spend, so it survives narrowing by
/// the dimensions that scope spend (Region, account id, tags) and not by the
/// ones that pick out individual recommendations within it.
fn savings_percentage_is_defined(filter: Option<&Filter>) -> bool {
    let Some(filter) = filter else {
        return true;
    };
    filter.restart_needed.is_none()
        && filter.rollback_possible.is_none()
        && filter.implementation_efforts.is_none()
        && filter.resource_types.is_none()
        && filter.action_types.is_none()
}
```
An absent `filter` returns `true` (supported), and an empty `Filter{}` also returns `true` because none of the five inspected members is set — so neither request has to filter by Region, account ID or tags to be served a figure.

The same file quotes the rule it is supposed to apply — `src/ops/list_recommendation_summaries.rs:369-375`:
```
/// What `metrics.savingsPercentage` reports when the request asked for the
/// metric but narrowed the view by a dimension the metric is not defined over.
/// `SummaryMetricsResult` is documented as "the results OR DESCRIPTIONS for the
/// additional metrics", and the model's note on this member says the metric "is
/// only supported when filtering by Region, account ID, or tags".
const SAVINGS_PERCENTAGE_FILTER_UNSUPPORTED: &str =
    "Savings percentage is only supported when filtering by Region, account ID, or tags.";
```

Where the value is put on the wire — `src/ops/list_recommendation_summaries.rs:330-337` and `429-443`:
```
        let metrics = savings_percentage_requested.then(|| SummaryMetricsResult {
            savings_percentage: Some(savings_percentage(
                input.filter.as_ref(),
```
```
    if let Some(description) = savings_percentage_unsupported(filter, mode) {
        return description.to_string();
    }
    let spend: f64 = deduped.iter().map(|row| row.monthly_cost(mode)).sum();
    format!(
        "{:.2}",
```

Test coverage pinning the current behaviour, and the reason it states — `tests/all/summary_metrics_and_refusals.rs:150-157`:
```
    // (case, the filter sent, whether the metric is defined over the dimensions
    // it narrows by). The supported dimensions are the model's note's — Region,
    // account id and tags — ...
    let filters: Vec<(&str, Value, bool)> = vec![
        ("no filter at all", json!({}), true),
```
The row's stated reason is the model note itself (quoted again in the suite header at `tests/all/summary_metrics_and_refusals.rs:13-15`), and that note is what the row contradicts: "no filter at all" names none of Region, account ID or tags. `tests/all/recommendation_summaries.rs:711` and `tests/all/preference_state_consistency.rs:344` read the same unfiltered metric.

## Steps to Reproduce

1. Build a router whose account is the organization's management account with member-account discount visibility set to `All`, then `UpdatePreferences{"savingsEstimationMode":"AfterDiscounts"}` (the mode is a precondition of the metric; `tests/all/summary_metrics_and_refusals.rs:136` builds exactly this with `enrolled_router_with_discounts_visible()`).
2. Call `ListRecommendationSummaries` with `{"groupBy":"Region","metrics":["SavingsPercentage"]}` — no `filter` member at all.
3. Observe `metrics.savingsPercentage` carries a numeric percentage (e.g. "23.45"), i.e. the metric is reported as supported.
4. Compare with the member's own documented rule, `smithy_query(query="doc", shape="SummaryMetricsResult", member="savingsPercentage")`: "Savings percentage is only supported when filtering by Region, account ID, or tags" — the request filtered by none of them, so the member should carry the description `SAVINGS_PERCENTAGE_FILTER_UNSUPPORTED` the crate already defines.
5. Repeat with `{"groupBy":"Region","filter":{},"metrics":["SavingsPercentage"]}` (an empty filter): the same figure is reported, because `savings_percentage_is_defined` only inspects the five narrowing members at `src/ops/list_recommendation_summaries.rs:471-475`.
